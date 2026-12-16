// SPDX-License-Identifier: MIT OR Apache-2.0
//! READ_REQ / READ_CPL handling (spec §13).
//!
//! READ_REQ: `address_or_tag` = remote address, `transaction_id` = request id,
//! payload = requested length as `u32 LE` (4 bytes). READ_CPL carries the
//! data in its payload and echoes the transaction id.

use crate::{Completion, PendingTable, TxnError, TxnKind};

/// Encodes a READ_REQ payload for `length` bytes.
#[must_use]
pub const fn request_payload(length: u32) -> [u8; 4] {
    length.to_le_bytes()
}

/// Parses a READ_REQ payload.
///
/// # Errors
/// [`TxnError::Malformed`] unless the body is 4 bytes and the length is non-zero.
pub fn parse_request_payload(body: &[u8]) -> Result<u32, TxnError> {
    if body.len() != 4 {
        return Err(TxnError::Malformed("READ_REQ body must be 4 bytes"));
    }
    let len = u32::from_le_bytes([body[0], body[1], body[2], body[3]]);
    if len == 0 {
        return Err(TxnError::Malformed("READ_REQ length is zero"));
    }
    Ok(len)
}

/// Tracks outstanding reads.
pub type ReadTracker<const N: usize> = PendingTable<N>;

/// Registers an outgoing read.
///
/// # Errors
/// Propagates [`TxnError`] from the pending table.
pub fn issue<const N: usize>(
    t: &mut ReadTracker<N>,
    id: u64,
    now_ns: u64,
    timeout_ns: u64,
) -> Result<(), TxnError> {
    t.issue(id, TxnKind::Read, now_ns, timeout_ns)
}

/// Completes a read when its READ_CPL arrives.
///
/// # Errors
/// [`TxnError::Unknown`] if no such read is pending.
pub fn complete<const N: usize>(
    t: &mut ReadTracker<N>,
    id: u64,
    now_ns: u64,
) -> Result<Completion, TxnError> {
    t.complete(id, now_ns)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn request_payload_roundtrip() {
        assert_eq!(parse_request_payload(&request_payload(4096)), Ok(4096));
        assert!(parse_request_payload(&request_payload(0)).is_err());
        assert!(parse_request_payload(&[1, 2]).is_err());
    }

    #[test]
    fn read_times_out_when_completion_is_lost() {
        let mut t: ReadTracker<2> = ReadTracker::new();
        issue(&mut t, 5, 0, 200).unwrap();
        assert!(complete(&mut t, 5, 150).is_ok());
        assert_eq!(complete(&mut t, 5, 160), Err(TxnError::Unknown(5)));
    }
}
