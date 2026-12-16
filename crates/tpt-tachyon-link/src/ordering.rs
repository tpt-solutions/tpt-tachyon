// SPDX-License-Identifier: MIT OR Apache-2.0
//! Ordering model (spec §17, invariant §22.2 "fenced transaction cannot pass
//! earlier incomplete transactions").
//!
//! Rules implemented:
//! * Transactions in different virtual channels are independent, except
//!   across a fence.
//! * A transaction may not complete while an earlier-issued, still incomplete
//!   fence covers its VC (later traffic cannot pass the fence).
//! * A fence may not complete while an earlier incomplete transaction on a VC
//!   in its mask exists (a fence cannot pass earlier work).
//! * A fence is also held back by earlier fences whose mask covers its own VC.

/// Maximum transactions tracked at once.
pub const MAX_TXNS: usize = 64;

/// Kind of a tracked transaction.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Ordinary read, write, or stream transaction.
    Normal,
    /// Ordering barrier over the VCs set in `mask` (bit n = VC n).
    Fence {
        /// VC mask.
        mask: u16,
    },
}

/// Ordering-tracker failures.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OrderError {
    /// `MAX_TXNS` transactions are already tracked.
    Full,
    /// Transaction id already issued.
    Duplicate(u64),
    /// Transaction id not known (never issued or already completed).
    Unknown(u64),
    /// Completion blocked by an ordering rule.
    Blocked(u64),
    /// VC out of range.
    InvalidVc(u8),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Entry {
    id: u64,
    vc: u8,
    kind: Kind,
    issue_no: u64,
}

/// Tracks issued-but-incomplete transactions and enforces the ordering rules.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OrderTracker {
    entries: [Option<Entry>; MAX_TXNS],
    next_issue: u64,
}

impl Default for OrderTracker {
    fn default() -> Self {
        Self::new()
    }
}

impl OrderTracker {
    /// Creates an empty tracker.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            entries: [None; MAX_TXNS],
            next_issue: 0,
        }
    }

    /// Records that transaction `id` on `vc` has been issued.
    ///
    /// # Errors
    /// [`OrderError::Full`], [`OrderError::Duplicate`] or [`OrderError::InvalidVc`].
    pub fn issue(&mut self, id: u64, vc: u8, kind: Kind) -> Result<(), OrderError> {
        if vc >= 16 {
            return Err(OrderError::InvalidVc(vc));
        }
        if self.find(id).is_some() {
            return Err(OrderError::Duplicate(id));
        }
        let slot = self
            .entries
            .iter_mut()
            .find(|e| e.is_none())
            .ok_or(OrderError::Full)?;
        *slot = Some(Entry {
            id,
            vc,
            kind,
            issue_no: self.next_issue,
        });
        self.next_issue += 1;
        Ok(())
    }

    /// Whether transaction `id` may complete right now.
    ///
    /// # Errors
    /// [`OrderError::Unknown`] if `id` is not tracked.
    pub fn can_complete(&self, id: u64) -> Result<bool, OrderError> {
        let e = self.find(id).ok_or(OrderError::Unknown(id))?;
        let earlier = self
            .entries
            .iter()
            .flatten()
            .filter(|x| x.issue_no < e.issue_no);
        for x in earlier {
            // Earlier fence covering this transaction's VC blocks it.
            if let Kind::Fence { mask } = x.kind {
                if mask & (1 << e.vc) != 0 {
                    return Ok(false);
                }
            }
            // A fence cannot pass earlier work in the VCs it orders.
            if let Kind::Fence { mask } = e.kind {
                if mask & (1 << x.vc) != 0 {
                    return Ok(false);
                }
            }
        }
        Ok(true)
    }

    /// Completes transaction `id`.
    ///
    /// # Errors
    /// [`OrderError::Blocked`] if an ordering rule forbids completion (the
    /// transaction stays tracked), or [`OrderError::Unknown`].
    pub fn complete(&mut self, id: u64) -> Result<(), OrderError> {
        if !self.can_complete(id)? {
            return Err(OrderError::Blocked(id));
        }
        for slot in self.entries.iter_mut() {
            if matches!(slot, Some(e) if e.id == id) {
                *slot = None;
                return Ok(());
            }
        }
        Err(OrderError::Unknown(id))
    }

    /// Number of incomplete transactions.
    #[must_use]
    pub fn pending(&self) -> usize {
        self.entries.iter().filter(|e| e.is_some()).count()
    }

    fn find(&self, id: u64) -> Option<Entry> {
        self.entries.iter().flatten().copied().find(|e| e.id == id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn independent_channels_complete_in_any_order() {
        let mut t = OrderTracker::new();
        t.issue(1, 2, Kind::Normal).unwrap(); // bulk write
        t.issue(2, 0, Kind::Normal).unwrap(); // control
        assert_eq!(t.can_complete(2), Ok(true));
        t.complete(2).unwrap();
        t.complete(1).unwrap();
        assert_eq!(t.pending(), 0);
    }

    #[test]
    fn fence_cannot_pass_earlier_incomplete_work() {
        let mut t = OrderTracker::new();
        t.issue(1, 2, Kind::Normal).unwrap();
        t.issue(2, 2, Kind::Fence { mask: 1 << 2 }).unwrap();
        assert_eq!(t.complete(2), Err(OrderError::Blocked(2)));
        t.complete(1).unwrap();
        t.complete(2).unwrap();
    }

    #[test]
    fn later_traffic_cannot_pass_fence() {
        let mut t = OrderTracker::new();
        t.issue(1, 2, Kind::Fence { mask: 1 << 2 }).unwrap();
        t.issue(2, 2, Kind::Normal).unwrap();
        assert_eq!(t.complete(2), Err(OrderError::Blocked(2)));
        t.complete(1).unwrap();
        t.complete(2).unwrap();
    }

    #[test]
    fn fence_only_orders_its_mask() {
        let mut t = OrderTracker::new();
        t.issue(1, 3, Kind::Normal).unwrap(); // VC3 not in mask
        t.issue(2, 2, Kind::Fence { mask: 1 << 2 }).unwrap();
        t.issue(3, 3, Kind::Normal).unwrap(); // VC3 later: not blocked by fence
        assert_eq!(t.can_complete(3), Ok(true));
        assert_eq!(t.can_complete(2), Ok(true));
        t.complete(2).unwrap();
    }

    #[test]
    fn posted_write_may_pass_read_unless_fenced() {
        let mut t = OrderTracker::new();
        t.issue(1, 2, Kind::Normal).unwrap(); // posted write, same VC
        t.issue(2, 2, Kind::Normal).unwrap(); // read, same VC, no fence
        assert_eq!(t.can_complete(2), Ok(true));
    }

    #[test]
    fn duplicates_and_capacity() {
        let mut t = OrderTracker::new();
        t.issue(1, 0, Kind::Normal).unwrap();
        assert_eq!(t.issue(1, 0, Kind::Normal), Err(OrderError::Duplicate(1)));
        assert_eq!(t.issue(9, 16, Kind::Normal), Err(OrderError::InvalidVc(16)));
        for i in 2..(MAX_TXNS as u64 + 1) {
            t.issue(i + 100, 0, Kind::Normal).unwrap_or(());
        }
        assert_eq!(t.issue(999, 0, Kind::Normal), Err(OrderError::Full));
    }
}
