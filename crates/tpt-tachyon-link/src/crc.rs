// SPDX-License-Identifier: MIT OR Apache-2.0
//! CRC helpers for the link layer. The polynomial and check value are defined
//! in `tpt_tachyon_core::crc` (CRC-32/IEEE, decision D-03).

pub use tpt_tachyon_core::crc::crc32;

/// Verifies a CRC-32 against `data`.
#[must_use]
pub fn verify(data: &[u8], expected: u32) -> bool {
    crc32(data) == expected
}

#[cfg(test)]
mod tests {
    use super::{crc32, verify};

    #[test]
    fn verify_matches_crc() {
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
        assert!(verify(b"123456789", 0xCBF4_3926));
        assert!(!verify(b"123456780", 0xCBF4_3926));
    }

    #[test]
    fn empty_input_has_zero_crc_and_any_bit_flip_is_detected() {
        assert_eq!(crc32(&[]), 0);
        let mut data = *b"tachyon header bytes";
        let good = crc32(&data);
        for i in 0..data.len() {
            data[i] ^= 0x01;
            assert!(!verify(&data, good), "bit flip at byte {i} went undetected");
            data[i] ^= 0x01;
        }
    }
}
