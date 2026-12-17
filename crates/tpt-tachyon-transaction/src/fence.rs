// SPDX-License-Identifier: MIT OR Apache-2.0
//! FENCE cell body and ordering enforcement (spec §17).
//!
//! FENCE body: `vc_mask u16 LE` (bit n = VC n is ordered by this fence).
//! Enforcement lives in [`tpt_tachyon_link::ordering::OrderTracker`]; this module
//! only defines the wire body and how a body maps onto the tracker.

use tpt_tachyon_link::ordering::Kind;

use crate::TxnError;

/// Encodes a FENCE body.
#[must_use]
pub const fn payload(vc_mask: u16) -> [u8; 2] {
    vc_mask.to_le_bytes()
}

/// Decodes a FENCE body.
///
/// # Errors
/// [`TxnError::Malformed`] unless the body is 2 bytes and the mask is non-zero.
pub fn parse_payload(body: &[u8]) -> Result<u16, TxnError> {
    if body.len() != 2 {
        return Err(TxnError::Malformed("FENCE body must be 2 bytes"));
    }
    let mask = u16::from_le_bytes([body[0], body[1]]);
    if mask == 0 {
        return Err(TxnError::Malformed("FENCE mask is empty"));
    }
    Ok(mask)
}

/// Tracker kind for a fence with `vc_mask`.
#[must_use]
pub const fn kind(vc_mask: u16) -> Kind {
    Kind::Fence { mask: vc_mask }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fence_body_roundtrip_and_validation() {
        assert_eq!(parse_payload(&payload(0b100)), Ok(0b100));
        assert!(parse_payload(&payload(0)).is_err());
        assert!(parse_payload(&[1]).is_err());
        assert_eq!(kind(0b100), Kind::Fence { mask: 0b100 });
    }

    #[test]
    fn fence_mask_is_little_endian_on_the_wire() {
        assert_eq!(payload(0x0102), [0x02, 0x01]);
        assert_eq!(parse_payload(&[0x02, 0x01]), Ok(0x0102));
        assert!(parse_payload(&[1, 0, 0]).is_err());
    }
}
