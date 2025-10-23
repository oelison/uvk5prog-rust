// src/main.rs
use anyhow::{bail, Context, Result};
use clap::{Parser, Subcommand};
use serialport::SerialPort;
use std::fs::File;
use std::io::Write;
use std::time::{Instant, Duration};

/// static 8-byte xor key derived from k5prog logs
const K5_XOR_KEY: [u8; 16] = [0x16, 0x6C, 0x14, 0xE6, 0x2E, 0x91, 0x0D, 0x40, 0x21, 0x35, 0xd5, 0x40, 0x13, 0x03, 0xe9, 0x80];


#[derive(Parser)]
#[command(name = "uvk5-rs")]
struct Cli {
    /// Serial port, e.g. /dev/ttyUSB2
    #[arg(short, long, default_value = "/dev/ttyUSB0")]
    port: String,

    #[arg(short, long)]
    /// Debug verbosity (0..3)
    verbose: Option<u8>,

    #[command(subcommand)]
    cmd: Commands,
}

#[derive(Subcommand)]
enum Commands {
    /// Do only the prepare/handshake (prints firmware)
    Prepare,
    /// Read EEPROM to given file (default eeprom.bin)
    Read {
        #[arg(short, long, default_value = "eeprom.bin")]
        out: String,
        #[arg(short='l', long, default_value_t = 0x2000u32)]
        /// total length to read (default 0x2000)
        length: u32,
        #[arg(short='b', long, default_value_t = 0x80u16)]
        /// block size (default 0x80)
        block: u16,
    },
}

fn main() -> Result<()> {
    let cli = Cli::parse();
    let verb = cli.verbose.unwrap_or(1);

    // Open port 38400, 8N1, raw
    let mut port = serialport::new(&cli.port, 38400)
        .data_bits(serialport::DataBits::Eight)
        .parity(serialport::Parity::None)
        .stop_bits(serialport::StopBits::One)
        .timeout(Duration::from_millis(500))
        .open()
        .with_context(|| format!("open serial port {}", &cli.port))?;

    // use file for low-level read/write
    match cli.cmd {
        Commands::Prepare => {
            let fw = prepare(&mut *port, verb)?;
            println!("Firmware: {}", fw);
        }
        Commands::Read { out, length, block } => {
            let fw = prepare(&mut *port, verb)?;
            println!("Firmware: {}", fw);
            read_eeprom(&mut *port, &out, length, block, verb)?;
        }
    }

    Ok(())
}

/// High-level prepare: send hello, receive response, extract firmware string
fn prepare(port: &mut dyn SerialPort, verbose: u8) -> Result<String> {
    // NOTE: this hello is taken from the k5prog C snippet you pasted
    let hello: [u8; 8] = [0x14, 0x05, 0x04, 0x00, 0x6a, 0x39, 0x57, 0x64];

    if verbose > 0 {
        eprintln!("-> send hello: {:02X?}", hello);
    }

    send_command(port, &hello, verbose)?;
    // k5prog waits and then receives a cmd struct
    let resp = receive_command(port, verbose)?;
    if verbose > 0 {
        eprintln!("<- raw resp: {:02X?}", resp);
    }

    // According to logs, cleartext payload starts at offset where first byte is 0x15
    // We'll try to find 0x15 0x05 in deobfuscated payload
    let clear = resp; // already deobfuscated in receive_command
    if verbose > 0 {
        eprintln!("<- clear resp: {:02X?}", clear);
    }

    // Find firmware string: in k5prog log appears after bytes: 15 05 <len?> 00 ... ASCII "2.01.39"
    // We'll search for ASCII-like segment
    let fw = extract_ascii(&clear).unwrap_or_else(|| "<unknown_fw>".to_string());

    Ok(fw)
}

fn receive_command(port: &mut dyn SerialPort, verbose: u8) -> Result<Vec<u8>> {
    let timeout_ms = 10000;
    let start = Instant::now();
    let mut buf = [0u8; 4096];
    let mut got: Vec<u8> = Vec::new();
    let headler_len = 4; // AB CD <len_lo> <len_hi>
    let crc_len = 2; // crc16
    let footer_len = 2; // DC BA

    loop {
        // small sleep to avoid busy loop
        std::thread::sleep(Duration::from_millis(20));
        // read
        if let Ok(n) = port.read(&mut buf)
            && n > 0 {
                got.extend_from_slice(&buf[..n]);
                if verbose > 1 {
                    eprintln!("<- read {} bytes, total got {}", n, got.len());
                }
            }

        // try parse header AB CD
        if let Some(pos) = find_subslice(&got, &[0xAB, 0xCD]) {
            // need at least header + 2 bytes len
            if got.len() >= pos + headler_len {
                let len_lo = got[pos + 2] as usize;
                let len_hi = got[pos + 3] as usize; // expected as 0
                let clear_len = (len_hi << 8) | len_lo; // data length
                let total_payload_len = clear_len + crc_len; // data + crc
                let total_packet_len = headler_len + clear_len + crc_len + footer_len; // header + len + payload + crc + footer(DC BA)

                if got.len() == pos + total_packet_len {
                    println!("got_len={} total_packet_len={} pos= {}", got.len(), total_packet_len, pos);
                    // extract obf payload
                    let obf_start = pos + 4;
                    let obf_end = obf_start + total_payload_len; // data + crc
                    let mut obf = got[obf_start..obf_end].to_vec();

                    // optional footer check
                    let footer_idx = obf_end;
                    let footer = &got[footer_idx .. footer_idx + 2];
                    if footer != [0xDC, 0xBA] && verbose > 0 {
                        eprintln!("Warning: missing footer bytes (expected DC BA) at idx {}", footer_idx);
                    }

                    if verbose > 1 {
                        eprintln!("<- total got     : {:02X?}", &got);
                        eprintln!("<- raw resp (obf): {:02X?}", &obf);
                    }

                    // Deobfuscate (in-place)
                    xor_with_key(&mut obf);

                    if verbose > 1 {
                        eprintln!("<- clear resp    : {:02X?}", &obf);
                    }

                    // split clear data and crc
                    if obf.len() < total_payload_len - 4 {
                        eprintln!("payload len mismatch: got {} expected {}", obf.len(), total_payload_len);
                        bail!("payload too short after deobfuscation");
                    }
                    println!("obf len {} total payload len {}", obf.len(), total_payload_len);
                    println!("clear_len={}", clear_len);
                    let data = obf[..clear_len].to_vec();
                    let got_crc_lo = obf[clear_len];
                    let got_crc_hi = obf[clear_len + 1];
                    let calc_crc = crc16_xmodem(&data);
                    if (got_crc_lo != (calc_crc & 0xff) as u8 || got_crc_hi != ((calc_crc >> 8) & 0xff) as u8)
                        && got_crc_lo != 0xff && got_crc_hi != 0xff {
                            bail!("CRC mismatch: got {:02X}{:02X} calc {:04X}", got_crc_hi, got_crc_lo, calc_crc);
                    }

                    // optional: remove parsed bytes from got (keep remainder)
                    // drop up to footer_end
                    let drop_end = pos + total_packet_len;
                    let _ = got.drain(0..drop_end);

                    return Ok(data);
                }
            }
        }

        if start.elapsed() > Duration::from_millis(timeout_ms) {
            bail!("receive timeout after {} ms; got {:02X?}", timeout_ms, got);
        }

        
    }
}

/// XOR-Obfuscation mit 16-Byte-Key (in-place)
fn xor_with_key(payload: &mut [u8]) {
    for (i, p) in payload.iter_mut().enumerate() {
        let k = K5_XOR_KEY[i % K5_XOR_KEY.len()];
        *p ^= k;
    }
}

fn crc16_xmodem(data: &[u8]) -> u16 {
    let mut crc: u16 = 0x0000;
    for &b in data {
        crc ^= (b as u16) << 8;
        for _ in 0..8 {
            if (crc & 0x8000) != 0 {
                crc = (crc << 1) ^ 0x1021;
            } else {
                crc <<= 1;
            }
        }
        crc &= 0xFFFF;
    }
    crc
}

/// Send command following k5prog format:
/// 0xAB 0xCD  <len_lo> <len_hi>  <obfuscated (data || crc_low || crc_high)>  0xDC 0xBA
fn send_command(port: &mut dyn SerialPort, clear: &[u8], verbose: u8) -> anyhow::Result<()> {
    // 1) CRC über KLARE Daten berechnen
    let crc = crc16_xmodem(clear);
    let crc_bytes = [(crc & 0xff) as u8, ((crc >> 8) & 0xff) as u8]; // low, high

    // 2) payload = clear || crc_low || crc_high
    let mut payload = Vec::with_capacity(clear.len() + 2);
    payload.extend_from_slice(clear);
    payload.extend_from_slice(&crc_bytes);

    // 3) obfuscate ENTIRE payload (data+crc) mit 16-Byte-Key
    xor_with_key(&mut payload);

    // 4) header: AB CD <clear_len_lo> <clear_len_hi> (clear_len = Länge der klaren Daten)
    let clear_len = clear.len() as u16;
    let mut packet = Vec::with_capacity(4 + payload.len() + 2);
    packet.push(0xAB);
    packet.push(0xCD);
    packet.push((clear_len & 0xFF) as u8);
    packet.push((clear_len >> 8) as u8);

    // 5) append obf payload + footer
    packet.extend_from_slice(&payload);
    packet.push(0xDC);
    packet.push(0xBA);

    if verbose > 0 {
        eprintln!("-> framed (raw send) {:02X?}", packet);
        eprintln!("-> clear payload    {:02X?}", clear);
        eprintln!("-> obf payload      {:02X?}", &packet[4..(4 + payload.len())]);
    }

    // 6) senden (verwende &file oder file, nicht rohen fd)
    port.write_all(&packet)?;
    if verbose > 0 {
        eprintln!("-> wrote {} bytes", packet.len());
    }
    Ok(())
}

/// search for ASCII-like substring and return as string (simple)
fn extract_ascii(buf: &[u8]) -> Option<String> {
    // find longest ASCII substring >=4 chars
    let mut best = (0usize, 0usize); // start, len
    let mut cur_s = None;
    for (i, &b) in buf.iter().enumerate() {
        if (0x20..=0x7e).contains(&b) {
            if cur_s.is_none() { cur_s = Some(i); }
        } else if let Some(s) = cur_s {
                let len = i - s;
                if len > best.1 { best = (s, len); }
                cur_s = None;
        }
    }
    if let Some(s) = cur_s {
        let len = buf.len() - s;
        if len > best.1 { best = (s, len); }
    }
    if best.1 >= 3 {
        let s = std::str::from_utf8(&buf[best.0..best.0 + best.1]).ok()?;
        return Some(s.to_string());
    }
    None
}

/// Helper: find subslice
fn find_subslice(hay: &[u8], needle: &[u8]) -> Option<usize> {
    hay.windows(needle.len()).position(|w| w == needle)
}

/// Read EEPROM blocks and write to file
fn read_eeprom_block(
    port: &mut dyn serialport::SerialPort,
    addr: u16,
    len: u16,
    verbose: u8,
) -> anyhow::Result<Vec<u8>> {
    // Build clear command
    let mut clear = Vec::with_capacity(8 + 6);
    clear.extend_from_slice(&[0x1B, 0x05, 0x08, 0x00]);
    clear.push((addr & 0xFF) as u8);
    clear.push(((addr >> 8) & 0xFF) as u8);
    clear.push((len & 0xFF) as u8);
    clear.push(((len >> 8) & 0xFF) as u8);
    clear.extend_from_slice(&[0x6a,  0x39,  0x57,  0x64]);

    if verbose > 0 {
        eprintln!("-> readmem addr=0x{:04X} len=0x{:02X}", addr, len);
    }

    // send (identisch zu deinem send_command)
    send_command(port, &clear, verbose)?;

    // receive and deobfuscate
    let data = receive_command(port, verbose)?;

    if verbose > 1 {
        eprintln!("<- eeprom data len={} bytes", data.len());
    }

    Ok(data[8..].to_vec())
}

fn dump_eeprom(
    port: &mut dyn serialport::SerialPort,
    total_len: u32,
    block: u16,
    out_path: &str,
    verbose: u8,
) -> anyhow::Result<()> {
    let mut file = File::create(out_path)?;
    let mut addr: u32 = 0;

    while addr < total_len {
        let len = std::cmp::min(block as u32, total_len - addr) as u16;
        let data = read_eeprom_block(port, addr as u16, len, verbose)?;
        if data.len() < len as usize {
            eprintln!(
                "Warning: got {} bytes (expected {}) at addr 0x{:04X}",
                data.len(),
                len,
                addr
            );
        }
        file.write_all(&data)?;
        addr += len as u32;
    }

    eprintln!("Done, wrote EEPROM dump to {}", out_path);
    Ok(())
}

fn read_eeprom(
    port: &mut dyn serialport::SerialPort,
    out_path: &str,
    total_len: u32,
    block: u16,
    verbose: u8,
) -> anyhow::Result<()> {
    println!("Reading EEPROM to {} (total_len=0x{:X}, block=0x{:X})", out_path, total_len, block);
    dump_eeprom(port, total_len, block, out_path, verbose)
}