// SPDX-License-Identifier: MIT OR Apache-2.0
//! Transaction layer (spec §9.3, §13). Bounded, allocation-free, `no_std`.
//!
//! Non-posted operations (reads, non-posted writes) are tracked until their
//! completion arrives or their deadline expires. Expiry produces an error
//! completion, so a transaction never silently disappears.

#![no_std]
#![forbid(unsafe_code)]
#![warn(missing_docs)]

pub mod dma;
pub mod fence;
pub mod read;
pub mod signal;
pub mod stream;
pub mod write;

use tpt_tachyon_core::error::WireCode;

/// Kind of tracked non-posted transaction.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TxnKind {
    /// READ_REQ awaiting READ_CPL.
    Read,
    /// WRITE_NONPOSTED awaiting WRITE_CPL.
    NonPostedWrite,
}

/// Outcome of a tracked transaction.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Completion {
    /// Completed normally after `latency_ns`.
    Ok {
        /// Transaction id.
        id: u64,
        /// Kind of transaction.
        kind: TxnKind,
        /// Issue-to-completion time, ns.
        latency_ns: u64,
    },
    /// Failed with an error completion.
    Error {
        /// Transaction id.
        id: u64,
        /// Kind of transaction.
        kind: TxnKind,
        /// Wire error code.
        code: WireCode,
    },
}

/// Transaction-layer errors.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TxnError {
    /// Pending table is full.
    Full,
    /// Transaction id is already pending.
    Duplicate(u64),
    /// Transaction id is not pending.
    Unknown(u64),
    /// Body bytes are malformed.
    Malformed(&'static str),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Pend {
    id: u64,
    kind: TxnKind,
    issued_ns: u64,
    deadline_ns: u64,
}

/// Fixed-capacity table of pending non-posted transactions.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PendingTable<const N: usize> {
    entries: [Option<Pend>; N],
}

impl<const N: usize> Default for PendingTable<N> {
    fn default() -> Self {
        Self::new()
    }
}

impl<const N: usize> PendingTable<N> {
    /// Creates an empty table.
    #[must_use]
    pub const fn new() -> Self {
        Self { entries: [None; N] }
    }

    /// Number of pending transactions.
    #[must_use]
    pub fn pending(&self) -> usize {
        self.entries.iter().filter(|e| e.is_some()).count()
    }

    /// Registers a transaction issued at `now_ns` with a relative `timeout_ns`.
    ///
    /// # Errors
    /// [`TxnError::Full`] or [`TxnError::Duplicate`].
    pub fn issue(
        &mut self,
        id: u64,
        kind: TxnKind,
        now_ns: u64,
        timeout_ns: u64,
    ) -> Result<(), TxnError> {
        if self.entries.iter().flatten().any(|e| e.id == id) {
            return Err(TxnError::Duplicate(id));
        }
        let slot = self
            .entries
            .iter_mut()
            .find(|e| e.is_none())
            .ok_or(TxnError::Full)?;
        *slot = Some(Pend {
            id,
            kind,
            issued_ns: now_ns,
            deadline_ns: now_ns.saturating_add(timeout_ns),
        });
        Ok(())
    }

    /// Completes a transaction at `now_ns`.
    ///
    /// # Errors
    /// [`TxnError::Unknown`] if the id is not pending.
    pub fn complete(&mut self, id: u64, now_ns: u64) -> Result<Completion, TxnError> {
        for slot in self.entries.iter_mut() {
            if let Some(p) = *slot {
                if p.id == id {
                    *slot = None;
                    return Ok(Completion::Ok {
                        id,
                        kind: p.kind,
                        latency_ns: now_ns.saturating_sub(p.issued_ns),
                    });
                }
            }
        }
        Err(TxnError::Unknown(id))
    }

    /// Writes timeout completions for every transaction past its deadline into
    /// `out`, returning how many were written. Leftover expired entries are
    /// reported on the next call.
    pub fn expire(&mut self, now_ns: u64, out: &mut [Completion]) -> usize {
        let mut n = 0;
        for slot in self.entries.iter_mut() {
            if n == out.len() {
                break;
            }
            if let Some(p) = *slot {
                if now_ns >= p.deadline_ns {
                    out[n] = Completion::Error {
                        id: p.id,
                        kind: p.kind,
                        code: WireCode::Timeout,
                    };
                    *slot = None;
                    n += 1;
                }
            }
        }
        n
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn completes_with_latency() {
        let mut t: PendingTable<4> = PendingTable::new();
        t.issue(1, TxnKind::Read, 1000, 500).unwrap();
        assert_eq!(
            t.complete(1, 1300),
            Ok(Completion::Ok {
                id: 1,
                kind: TxnKind::Read,
                latency_ns: 300
            })
        );
        assert_eq!(t.complete(1, 1400), Err(TxnError::Unknown(1)));
    }

    #[test]
    fn timeout_produces_error_completion() {
        let mut t: PendingTable<4> = PendingTable::new();
        t.issue(9, TxnKind::NonPostedWrite, 0, 100).unwrap();
        let mut out = [Completion::Ok {
            id: 0,
            kind: TxnKind::Read,
            latency_ns: 0,
        }; 4];
        assert_eq!(t.expire(99, &mut out), 0);
        assert_eq!(t.expire(100, &mut out), 1);
        assert_eq!(
            out[0],
            Completion::Error {
                id: 9,
                kind: TxnKind::NonPostedWrite,
                code: WireCode::Timeout
            }
        );
        assert_eq!(t.pending(), 0);
    }

    #[test]
    fn full_and_duplicate_are_reported() {
        let mut t: PendingTable<1> = PendingTable::new();
        t.issue(1, TxnKind::Read, 0, 10).unwrap();
        assert_eq!(
            t.issue(1, TxnKind::Read, 0, 10),
            Err(TxnError::Duplicate(1))
        );
        assert_eq!(t.issue(2, TxnKind::Read, 0, 10), Err(TxnError::Full));
    }
}
