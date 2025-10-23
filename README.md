# uvk5prog-rust

A Rust reimplementation of the Quansheng UV-K5 EEPROM programming protocol. It can communicate with the radio via serial port and perform read or write operations similar to the original `k5prog` tool — but written in safe and modern Rust.

---

## Features

- Detect and handshake with Quansheng UV-K5 radios
- Read EEPROM blocks reliably (tested on firmware 2.01.39)
- Fully compatible serial framing, XOR obfuscation, and CRC handling
- Designed to run under Linux using the `serialport` crate
- Simple command-line interface

---

## TODO

- Detect windows and use the windows serial ports
- eeprom write implementation
- firmware write implementation
- SLINT Gui interface for changing EEPROM data
- reduce overwelming debug messages

---

## Protocol Notes

This project is a **clean-room reimplementation** of the UV-K5 protocol. All protocol details were obtained through public device behavior and packet analysis. No GPL-licensed source code from `k5prog` or any other project has been copied or used.

The implementation follows the same binary format for compatibility only.

---

## Building

```
bash
git clone https://github.com/oelison/uvk5prog-rust.git
cd uvk5prog-rust
cargo build
```

---

## Example usage:
Connection check:

`cargo run -- --port /dev/ttyUSB0 prepare`

Read the eeprom

`cargo run -- --port /dev/ttyUSB0 read --out eeprom.bin`

---

## License

This project is licensed under the MIT License

---

## Acknowledgements

- Original reverse engineering work by the k5prog project (GPLv3) by Jacek Lipkowski — for providing valuable protocol insights.
- Quansheng UV-K5 user community for open documentation and testing.

---

## Disclaimer

Use at your own risk. Writing incorrect data to the radio's EEPROM may brick your device. The author assumes no responsibility for damage or data loss.

---

## Protocol Documentation

A concise description of the UV-K5 serial protocol can be found in `docs/protocol.md`,  
containing frame structure, CRC details, and example packets.
