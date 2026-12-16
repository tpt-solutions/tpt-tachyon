// SPDX-License-Identifier: MIT OR Apache-2.0
//! Checks the encoder's byte layout against the machine-readable schema in
//! formal/cell_schema/cell_header.txt (the single source for docs and tests).

use tpt_tachyon_core::cell::{self, flags, CellSize, Header};
use tpt_tachyon_core::opcode::Opcode;

const SCHEMA: &str = include_str!("../../../formal/cell_schema/cell_header.txt");

/// Returns (offset, size) for a named field from the schema file.
fn field(name: &str) -> (usize, usize) {
    for line in SCHEMA.lines() {
        let cols: Vec<&str> = line.split_whitespace().collect();
        if cols.len() >= 3 && cols[0] == name {
            return (cols[1].parse().unwrap(), cols[2].parse().unwrap());
        }
    }
    panic!("field {name} missing from schema");
}

fn read_le(buf: &[u8], name: &str) -> u64 {
    let (off, size) = field(name);
    buf[off..off + size]
        .iter()
        .rev()
        .fold(0u64, |acc, &b| (acc << 8) | u64::from(b))
}

#[test]
fn encoder_matches_schema_offsets() {
    let mut h = Header::new(Opcode::Stream, 5, 0xA1B2_C3D4, 3);
    h.key_epoch = 0x3C;
    h.transaction_id = 0x0102_0304_0506_0708;
    h.address_or_tag = 0x1112_1314_1516_1718;
    h.flags = flags::LAST_IN_TXN;
    let mut buf = [0u8; 64];
    cell::encode(&h, &[9, 9, 9], CellSize::B64, &mut buf).unwrap();

    assert_eq!(read_le(&buf, "version"), 0x01);
    assert_eq!(read_le(&buf, "cell_type"), 2);
    assert_eq!(read_le(&buf, "opcode"), 0x0040);
    assert_eq!(read_le(&buf, "header_len"), 40);
    assert_eq!(read_le(&buf, "payload_len"), 3);
    assert_eq!(read_le(&buf, "virtual_channel"), 5);
    assert_eq!(read_le(&buf, "key_epoch"), 0x3C);
    assert_eq!(read_le(&buf, "sequence"), 0xA1B2_C3D4);
    assert_eq!(read_le(&buf, "transaction_id"), 0x0102_0304_0506_0708);
    assert_eq!(read_le(&buf, "address_or_tag"), 0x1112_1314_1516_1718);
    assert_eq!(read_le(&buf, "flags"), u64::from(flags::LAST_IN_TXN));
    assert_eq!(field("header_crc"), (36, 4));
    assert_eq!(field("payload_start"), (40, 0));
    // The schema's header CRC must cover exactly bytes 0..36.
    let crc = tpt_tachyon_core::crc::crc32(&buf[..36]);
    assert_eq!(read_le(&buf, "header_crc"), u64::from(crc));
}
