// SPDX-License-Identifier: MIT OR Apache-2.0
//! WRITE_POSTED (no completion) and WRITE_NONPOSTED / WRITE_CPL (spec §13, §17).
//!
//! Posted writes are fire-and-forget and are never tracked. Posted writes may
//! complete before later reads unless a fence separates them.

use tpt_tachyon_core::cell::flags;

use crate::{Completion, PendingTable, TxnError, TxnKind};

/// Flags to set on a WRITE_POSTED cell.
pub const POSTED_FLAGS: u32 = flags::POSTED;

/// Tracks non-posted writes awaiting WRITE_CPL.
pub type WriteTracker<const N: usize> = PendingTable<N>;

/// Registers a non-posted write.
///
/// # Errors
/// Propagates [`TxnError`] from the pending table.
pub fn issue_nonposted<const N: usize>(
    t: &mut WriteTracker<N>,
    id: u64,
    now_ns: u64,
    timeout_ns: u64,
) -> Result<(), TxnError> {
    t.issue(id, TxnKind::NonPostedWrite, now_ns, timeout_ns)
}

/// Completes a non-posted write when its WRITE_CPL arrives.
///
/// # Errors
/// [`TxnError::Unknown`] if no such write is pending.
pub fn complete_nonposted<const N: usize>(
    t: &mut WriteTracker<N>,
    id: u64,
    now_ns: u64,
) -> Result<Completion, TxnError> {
    t.complete(id, now_ns)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::TxnKind;

    #[test]
    fn nonposted_write_completes_and_is_typed() {
        let mut t: WriteTracker<2> = WriteTracker::new();
        issue_nonposted(&mut t, 3, 0, 1000).unwrap();
        assert_eq!(
            complete_nonposted(&mut t, 3, 40),
            Ok(Completion::Ok {
                id: 3,
                kind: TxnKind::NonPostedWrite,
                latency_ns: 40
            })
        );
    }

    #[test]
    fn posted_flag_value_is_stable() {
        assert_eq!(POSTED_FLAGS, 1 << 2);
    }
}
