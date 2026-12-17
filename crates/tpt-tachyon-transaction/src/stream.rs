// SPDX-License-Identifier: MIT OR Apache-2.0
//! STREAM receive semantics for loss-tolerant reliability modes (R0/R1).
//!
//! No retransmission happens here. The receiver classifies each arriving
//! sequence number, counts losses, and counts out-of-order arrivals as ordering
//! violations, which the metrics layer reports (spec §24 metrics).

/// Classification of one arriving stream cell.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StreamEvent {
    /// Expected next sequence.
    InOrder,
    /// Sequence jumped ahead; `lost` cells were skipped.
    Gap {
        /// Number of skipped sequence numbers.
        lost: u32,
    },
    /// Sequence arrived after a later one (ordering violation).
    OutOfOrder,
    /// Sequence seen before (duplicate); dropped.
    Duplicate,
}

/// Per-channel stream receiver state.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct StreamReceiver {
    next: Option<u32>,
    /// Total cells lost to gaps.
    pub lost: u64,
    /// Total out-of-order arrivals.
    pub out_of_order: u64,
    /// Total duplicates dropped.
    pub duplicates: u64,
}

impl StreamReceiver {
    /// Creates a receiver with no history.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            next: None,
            lost: 0,
            out_of_order: 0,
            duplicates: 0,
        }
    }

    /// Classifies an arriving cell. Only sequences in a recent window are
    /// tracked for duplicates; older arrivals count as out of order.
    pub fn observe(&mut self, seq: u32) -> StreamEvent {
        let Some(next) = self.next else {
            self.next = Some(seq.wrapping_add(1));
            return StreamEvent::InOrder;
        };
        let ahead = seq.wrapping_sub(next);
        if ahead == 0 {
            self.next = Some(next.wrapping_add(1));
            StreamEvent::InOrder
        } else if ahead < 1 << 31 {
            let lost = ahead;
            self.lost += u64::from(lost);
            self.next = Some(seq.wrapping_add(1));
            StreamEvent::Gap { lost }
        } else if seq.wrapping_add(1) == next {
            self.duplicates += 1;
            StreamEvent::Duplicate
        } else {
            self.out_of_order += 1;
            StreamEvent::OutOfOrder
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_in_order_gap_and_reorder() {
        let mut r = StreamReceiver::new();
        assert_eq!(r.observe(0), StreamEvent::InOrder);
        assert_eq!(r.observe(1), StreamEvent::InOrder);
        assert_eq!(r.observe(4), StreamEvent::Gap { lost: 2 });
        assert_eq!(r.observe(3), StreamEvent::OutOfOrder);
        assert_eq!(r.observe(4), StreamEvent::Duplicate);
        assert_eq!(r.lost, 2);
        assert_eq!(r.out_of_order, 1);
        assert_eq!(r.duplicates, 1);
    }

    #[test]
    fn sequence_wraps_around_u32() {
        let mut r = StreamReceiver::new();
        assert_eq!(r.observe(u32::MAX - 1), StreamEvent::InOrder);
        assert_eq!(r.observe(u32::MAX), StreamEvent::InOrder);
        assert_eq!(r.observe(0), StreamEvent::InOrder, "wrap is not a gap");
        assert_eq!(r.observe(2), StreamEvent::Gap { lost: 1 });
        assert_eq!(r.lost, 1);
    }
}
