# Quansheng UV-K5 Serial Protocol (Reverse Engineered)

This document describes the binary protocol used by the Quansheng UV-K5 radio to exchange EEPROM and firmware data over a serial port. It is based on analysis of actual device communication and reimplementation in Rust within the `uvk5prog-rust` project.

---

## Overview

Communication is performed over a standard USB-Serial bridge
(e.g. Prolific PL2303, `/dev/ttyUSB0`) with:

- **Baud rate:** 38400
- **Data bits:** 8
- **Parity:** none
- **Stop bits:** 1
- **Flow control:** none

All packets are framed, obfuscated with XOR, and may include a CRC-16 checksum for sending. At receiving the checksum seems to be every time 0xFFFF.

---

## Frame Structure

Each packet exchanged between the PC and the radio is framed like this:

| Field | Size | Description |
|:------|:----:|:------------|
| Header | 2 bytes | Always `AB CD` |
| Length | 2 bytes (LE) | Number of bytes following until CRC and footer |
| Payload | N bytes | Command data (obfuscated) |
| CRC | 2 bytes | calculated for send, 0xFFFF at recieve |
| Footer | 2 bytes | Always `DC BA` |

### Example Frame

AB, CD, 08, 00, 02, 69, 10, E6, 44, A8, 5A, 24, B9, A9, DC, BA

| Field | Meaning |
|:------|:--------|
| `AB CD` | Header |
| `08 00` | Payload length = 8 bytes |
| `02 69 10 E6 44 A8 5A 24` | Obfuscated payload 8 Bytes |
| `B9 A9` | CRC |
| `DC BA` | Footer |
| (before obfuscation: `14 05 04 00 6A 39 57 64`) | Decrypted command |

---

## XOR Obfuscation

All payload bytes are XOR-obfuscated using a repeating 16-byte key:

```
16 6C 14 E6 2E 91 0D 40 21 35 D5 40 13 03 E9 80
```

---

## CRC-16 (XMODEM)

The radio expects all *outgoing* (PC→Radio) payloads to include a CRC-16 checksum at the end of the clear payload before obfuscation.

- **Polynomial:** `0x1021`
- **Initial value:** `0x0000`
- **Byte order:** Little-endian (low byte first)

**Note:** Radio→PC responses always contain `FF FF` instead of a CRC.

---

### Read EEPROM Block

| Purpose | Read a 128-byte EEPROM block |
|:---------|:----------------------------|
| Clear Payload | `1B 05 08 00 <addr_lo> <addr_hi> <len_lo> <len_hi> 6A 39 57 64` |
| Typical Example | `1B 05 08 00 00 00 80 00 6A 39 57 64` |
| Response | 8-byte header + 128-byte EEPROM data + `FF FF` marker |

**Response Header Layout:**

| Offset | Size | Description |
|:-------|:----:|:------------|
| 0x00 | 1 | Command ID (`1C`) |
| 0x01 | 1 | Type (`05`) |
| 0x02 | 2 | Payload length (including header) |
| 0x04 | 2 | Block offset |
| 0x06 | 2 | Data length |
| 0x08 | n | Actual EEPROM data (e.g. 128 bytes) |

---

## Known Constants

| Symbol | Value | Meaning |
|:--------|:------|:--------|
| Header | `AB CD` | Packet start |
| Footer | `DC BA` | Packet end |
| XOR Key | `16 6C 14 E6 2E 91 0D 40 21 35 D5 40 13 03 E9 80` | Payload obfuscation |
| CRC Poly | `0x1021` | XMODEM |
| Baud Rate | `38400` | Serial speed |
| Default Block | `0x80` (128) | EEPROM read size |

---

## Acknowledgements

This documentation was reconstructed from analysis of live communication with
a Quansheng UV-K5 and cross-checked against `k5prog` (GPLv3) logs.

No GPL-licensed source code has been copied or reused.
All examples are from protocol captures and independent reimplementation.

Copyright (c) 2025 Christian Oelschlegel — licensed under MIT.
