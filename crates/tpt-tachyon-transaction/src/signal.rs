// SPDX-License-Identifier: MIT OR Apache-2.0
//! DOORBELL and INTERRUPT bodies (spec §13).
//!
//! DOORBELL body (6 bytes): `queue u16 | value u32`, LE.
//! INTERRUPT body (2 bytes): `vector u16`, LE.

use crate::TxnError;

/// A doorbell ring: tells the remote device that queue `queue` has new work up to `value`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Doorbell {
    /// Queue identifier.
    pub queue: u16,
    /// New tail / producer index.
    pub value: u32,
}

impl Doorbell {
    /// Encodes the body.
    #[must_use]
    pub fn encode(&self) -> [u8; 6] {
        let q = self.queue.to_le_bytes();
        let v = self.value.to_le_bytes();
        [q[0], q[1], v[0], v[1], v[2], v[3]]
    }

    /// Decodes the body.
    ///
    /// # Errors
    /// [`TxnError::Malformed`] unless the body is exactly 6 bytes.
    pub fn decode(body: &[u8]) -> Result<Self, TxnError> {
        if body.len() != 6 {
            return Err(TxnError::Malformed("DOORBELL body must be 6 bytes"));
        }
        Ok(Self {
            queue: u16::from_le_bytes([body[0], body[1]]),
            value: u32::from_le_bytes([body[2], body[3], body[4], body[5]]),
        })
    }
}

/// Encodes an INTERRUPT body for `vector`.
#[must_use]
pub const fn interrupt_payload(vector: u16) -> [u8; 2] {
    vector.to_le_bytes()
}

/// Decodes an INTERRUPT body.
///
/// # Errors
/// [`TxnError::Malformed`] unless the body is exactly 2 bytes.
pub fn parse_interrupt(body: &[u8]) -> Result<u16, TxnError> {
    if body.len() != 2 {
        return Err(TxnError::Malformed("INTERRUPT body must be 2 bytes"));
    }
    Ok(u16::from_le_bytes([body[0], body[1]]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn doorbell_roundtrip() {
        let d = Doorbell {
            queue: 7,
            value: 0xDEAD_BEEF,
        };
        assert_eq!(Doorbell::decode(&d.encode()), Ok(d));
        assert!(Doorbell::decode(&[0; 5]).is_err());
    }

    #[test]
    fn interrupt_roundtrip() {
        assert_eq!(parse_interrupt(&interrupt_payload(0x0102)), Ok(0x0102));
        assert!(parse_interrupt(&[1]).is_err());
    }
}
