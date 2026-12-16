// SPDX-License-Identifier: MIT OR Apache-2.0
//! CRC-32 used for cell header and optional payload protection.
//!
//! Polynomial: IEEE 802.3 (0x04C11DB7), reflected form 0xEDB88320, init
//! 0xFFFFFFFF, final XOR 0xFFFFFFFF (the same CRC-32 as zlib/PNG). Check value
//! for ASCII "123456789" is 0xCBF43926. Chosen for its ubiquity in hardware
//! (Ethernet/PCIe-style) and its permissive, well-documented definition.

const POLY_REFLECTED: u32 = 0xEDB8_8320;

const TABLE: [u32; 256] = make_table();

const fn make_table() -> [u32; 256] {
    let mut table = [0u32; 256];
    let mut i = 0;
    while i < 256 {
        let mut c = i as u32;
        let mut k = 0;
        while k < 8 {
            c = if c & 1 != 0 {
                POLY_REFLECTED ^ (c >> 1)
            } else {
                c >> 1
            };
            k += 1;
        }
        table[i] = c;
        i += 1;
    }
    table
}

/// Computes the CRC-32 of `data`.
#[must_use]
pub const fn crc32(data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    let mut i = 0;
    while i < data.len() {
        crc = TABLE[((crc ^ data[i] as u32) & 0xFF) as usize] ^ (crc >> 8);
        i += 1;
    }
    !crc
}

#[cfg(test)]
mod tests {
    use super::crc32;

    #[test]
    fn check_value() {
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
    }

    #[test]
    fn empty_input() {
        assert_eq!(crc32(b""), 0);
    }
}
