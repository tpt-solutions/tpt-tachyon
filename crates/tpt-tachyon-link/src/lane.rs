// SPDX-License-Identifier: MIT OR Apache-2.0
//! Lane bonding: striping, skew-tolerant reordering, lane health and the
//! adaptive active-lane mask (spec §11, decisions D-07, D-08).

use tpt_tachyon_core::session::MAX_LANES;

/// Set of active lanes, one bit per lane.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LaneMask(u8);

impl LaneMask {
    /// Mask with lanes `0..n` active.
    #[must_use]
    pub const fn all(n: u8) -> Self {
        let n = if n > MAX_LANES { MAX_LANES } else { n };
        Self(if n == 8 { 0xFF } else { (1u8 << n) - 1 })
    }

    /// Mask from raw bits.
    #[must_use]
    pub const fn from_bits(bits: u8) -> Self {
        Self(bits)
    }

    /// Raw bits.
    #[must_use]
    pub const fn bits(self) -> u8 {
        self.0
    }

    /// Number of active lanes.
    #[must_use]
    pub const fn count(self) -> u8 {
        self.0.count_ones() as u8
    }

    /// Whether `lane` is active.
    #[must_use]
    pub const fn contains(self, lane: u8) -> bool {
        lane < MAX_LANES && self.0 & (1 << lane) != 0
    }

    /// Lane number of the `n`-th active lane (0-based).
    #[must_use]
    pub fn nth_active(self, n: u8) -> Option<u8> {
        (0..MAX_LANES)
            .filter(|l| self.contains(*l))
            .nth(usize::from(n))
    }

    /// Mask with `lane` removed.
    #[must_use]
    pub const fn without(self, lane: u8) -> Self {
        Self(self.0 & !(1 << lane))
    }

    /// Mask with `lane` added.
    #[must_use]
    pub const fn with(self, lane: u8) -> Self {
        Self(self.0 | (1 << lane))
    }
}

/// Lane for a cell with `sequence`: round-robin over the active lanes, so
/// cell 0 -> first active lane, cell 1 -> second, and so on (spec §11.1).
#[must_use]
pub fn stripe_lane(sequence: u32, active: LaneMask) -> Option<u8> {
    let n = active.count();
    if n == 0 {
        return None;
    }
    active.nth_active((sequence % u32::from(n)) as u8)
}

/// Running health statistics for one lane.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LaneStats {
    /// Successful deliveries observed.
    pub samples: u32,
    /// Corrupted or lost cells observed.
    pub errors: u32,
    /// Sum of latencies, nanoseconds.
    pub latency_sum_ns: u64,
    /// Exponentially smoothed jitter (mean absolute latency change), ns.
    pub jitter_ns: u32,
    /// Largest reorder distance (cells ahead of the expected sequence).
    pub max_reorder_distance: u16,
    last_latency_ns: u64,
}

impl LaneStats {
    /// Records a delivered cell.
    pub fn record_delivery(&mut self, latency_ns: u64, reorder_distance: u16) {
        if self.samples > 0 {
            let delta = latency_ns.abs_diff(self.last_latency_ns);
            let delta = delta.min(u64::from(u32::MAX)) as u32;
            // jitter = jitter + (delta - jitter) / 8, in integer arithmetic.
            let j = i64::from(self.jitter_ns);
            self.jitter_ns = (j + (i64::from(delta) - j) / 8) as u32;
        }
        self.samples = self.samples.saturating_add(1);
        self.latency_sum_ns = self.latency_sum_ns.saturating_add(latency_ns);
        self.last_latency_ns = latency_ns;
        self.max_reorder_distance = self.max_reorder_distance.max(reorder_distance);
    }

    /// Records a corrupted or lost cell.
    pub fn record_error(&mut self) {
        self.errors = self.errors.saturating_add(1);
    }

    /// Mean latency in nanoseconds, or 0 with no samples.
    #[must_use]
    pub fn mean_latency_ns(&self) -> u64 {
        if self.samples == 0 {
            0
        } else {
            self.latency_sum_ns / u64::from(self.samples)
        }
    }

    /// Error rate in parts per million over all attempts.
    #[must_use]
    pub fn error_ppm(&self) -> u32 {
        let total = u64::from(self.samples) + u64::from(self.errors);
        if total == 0 {
            return 0;
        }
        (u64::from(self.errors) * 1_000_000 / total) as u32
    }
}

/// Thresholds that drive lane degradation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LanePolicy {
    /// Degrade a lane whose error rate exceeds this (ppm).
    pub max_error_ppm: u32,
    /// Degrade a lane whose jitter exceeds this (ns).
    pub max_jitter_ns: u32,
    /// Do not judge a lane until it has this many samples.
    pub min_samples: u32,
}

/// Outcome of one lane-health evaluation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LaneChange {
    /// Lane removed from the active set.
    Degraded(u8),
    /// Lane reinstated into the active set.
    Recovered(u8),
}

/// Owns the active-lane mask and per-lane statistics.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LaneManager {
    total: LaneMask,
    active: LaneMask,
    stats: [LaneStats; MAX_LANES as usize],
    policy: LanePolicy,
}

impl LaneManager {
    /// Creates a manager for `lanes` lanes, all active.
    #[must_use]
    pub const fn new(lanes: u8, policy: LanePolicy) -> Self {
        Self {
            total: LaneMask::all(lanes),
            active: LaneMask::all(lanes),
            stats: [LaneStats {
                samples: 0,
                errors: 0,
                latency_sum_ns: 0,
                jitter_ns: 0,
                max_reorder_distance: 0,
                last_latency_ns: 0,
            }; MAX_LANES as usize],
            policy,
        }
    }

    /// Currently active lanes.
    #[must_use]
    pub const fn active(&self) -> LaneMask {
        self.active
    }

    /// Statistics for `lane`.
    #[must_use]
    pub fn stats(&self, lane: u8) -> Option<&LaneStats> {
        self.stats.get(usize::from(lane))
    }

    /// Mutable statistics for `lane`.
    pub fn stats_mut(&mut self, lane: u8) -> Option<&mut LaneStats> {
        self.stats.get_mut(usize::from(lane))
    }

    /// Lanes that carry duplicated control cells (R4, §11.3): every active lane.
    #[must_use]
    pub const fn control_lanes(&self) -> LaneMask {
        self.active
    }

    /// Judges active lanes and degrades at most one per call.
    ///
    /// Invariant: the last active lane is never removed, so control traffic
    /// always has at least one live lane during degradation.
    pub fn evaluate(&mut self) -> Option<LaneChange> {
        for lane in 0..MAX_LANES {
            if !self.active.contains(lane) || self.active.count() <= 1 {
                continue;
            }
            let s = self.stats[usize::from(lane)];
            if s.samples + s.errors < self.policy.min_samples {
                continue;
            }
            if s.error_ppm() > self.policy.max_error_ppm || s.jitter_ns > self.policy.max_jitter_ns
            {
                self.active = self.active.without(lane);
                return Some(LaneChange::Degraded(lane));
            }
        }
        None
    }

    /// Reinstates a lane that was previously degraded. Resets its statistics
    /// so it is judged afresh. Returns `None` if the lane is not part of the link.
    pub fn reinstate(&mut self, lane: u8) -> Option<LaneChange> {
        if !self.total.contains(lane) || self.active.contains(lane) {
            return None;
        }
        self.active = self.active.with(lane);
        self.stats[usize::from(lane)] = LaneStats::default();
        Some(LaneChange::Recovered(lane))
    }
}

/// Failures of the reorder buffer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReorderError {
    /// Sequence is further ahead than the window allows.
    WindowExceeded {
        /// Sequence offered.
        seq: u32,
        /// Next sequence the receiver expects.
        expected: u32,
    },
}

/// Result of inserting a cell into the reorder buffer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Inserted {
    /// Cell is buffered awaiting earlier cells.
    Buffered,
    /// Cell was already delivered or buffered; it is dropped (dedup).
    Duplicate,
}

/// Bounded receive-side reorder window. Delivers cells strictly in sequence
/// order and suppresses duplicates, which also guarantees a retried cell is
/// never delivered twice (spec §22.2).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReorderBuffer<const N: usize, T: Copy> {
    expected: u32,
    slots: [Option<(u32, T)>; N],
    max_distance: u16,
}

impl<const N: usize, T: Copy> ReorderBuffer<N, T> {
    /// Creates an empty buffer expecting `first` next.
    #[must_use]
    pub const fn new(first: u32) -> Self {
        Self {
            expected: first,
            slots: [None; N],
            max_distance: 0,
        }
    }

    /// Next sequence number the buffer will deliver.
    #[must_use]
    pub const fn expected(&self) -> u32 {
        self.expected
    }

    /// Number of cells currently buffered.
    #[must_use]
    pub fn occupancy(&self) -> usize {
        self.slots.iter().filter(|s| s.is_some()).count()
    }

    /// Largest reorder distance seen so far.
    #[must_use]
    pub const fn max_distance(&self) -> u16 {
        self.max_distance
    }

    /// Inserts a cell.
    ///
    /// # Errors
    /// [`ReorderError::WindowExceeded`] if `seq` is `N` or more ahead of the
    /// expected sequence.
    pub fn insert(&mut self, seq: u32, item: T) -> Result<Inserted, ReorderError> {
        let dist = seq.wrapping_sub(self.expected);
        if dist >= 1 << 31 {
            // Behind the delivery point: already delivered.
            return Ok(Inserted::Duplicate);
        }
        if dist as usize >= N {
            return Err(ReorderError::WindowExceeded {
                seq,
                expected: self.expected,
            });
        }
        if self.slots.iter().flatten().any(|(s, _)| *s == seq) {
            return Ok(Inserted::Duplicate);
        }
        let Some(free) = self.slots.iter_mut().find(|s| s.is_none()) else {
            return Err(ReorderError::WindowExceeded {
                seq,
                expected: self.expected,
            });
        };
        *free = Some((seq, item));
        self.max_distance = self.max_distance.max(dist as u16);
        Ok(Inserted::Buffered)
    }

    /// Pops the next in-order cell, if it has arrived.
    pub fn pop_ready(&mut self) -> Option<(u32, T)> {
        let expected = self.expected;
        for slot in self.slots.iter_mut() {
            if let Some((s, item)) = *slot {
                if s == expected {
                    *slot = None;
                    self.expected = expected.wrapping_add(1);
                    return Some((s, item));
                }
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const POLICY: LanePolicy = LanePolicy {
        max_error_ppm: 1000,
        max_jitter_ns: 500,
        min_samples: 4,
    };

    #[test]
    fn striping_is_round_robin_over_active_lanes() {
        let m = LaneMask::all(4);
        let lanes: [u8; 5] = [0, 1, 2, 3, 0];
        for (seq, want) in lanes.iter().enumerate() {
            assert_eq!(stripe_lane(seq as u32, m), Some(*want));
        }
        let degraded = m.without(2);
        assert_eq!(stripe_lane(2, degraded), Some(3));
        assert_eq!(stripe_lane(0, LaneMask::from_bits(0)), None);
    }

    #[test]
    fn reorder_delivers_in_order_and_dedups() {
        let mut rb: ReorderBuffer<8, u8> = ReorderBuffer::new(0);
        assert_eq!(rb.insert(2, 2), Ok(Inserted::Buffered));
        assert_eq!(rb.insert(1, 1), Ok(Inserted::Buffered));
        assert_eq!(rb.pop_ready(), None);
        assert_eq!(rb.insert(0, 0), Ok(Inserted::Buffered));
        assert_eq!(rb.pop_ready(), Some((0, 0)));
        assert_eq!(rb.pop_ready(), Some((1, 1)));
        assert_eq!(rb.pop_ready(), Some((2, 2)));
        assert_eq!(rb.pop_ready(), None);
        // A retransmitted copy of an already-delivered cell is suppressed.
        assert_eq!(rb.insert(1, 1), Ok(Inserted::Duplicate));
        assert_eq!(rb.max_distance(), 2);
    }

    #[test]
    fn duplicate_while_buffered_is_suppressed() {
        let mut rb: ReorderBuffer<4, u8> = ReorderBuffer::new(0);
        assert_eq!(rb.insert(3, 3), Ok(Inserted::Buffered));
        assert_eq!(rb.insert(3, 3), Ok(Inserted::Duplicate));
        assert_eq!(rb.occupancy(), 1);
    }

    #[test]
    fn window_bound_is_enforced() {
        let mut rb: ReorderBuffer<4, u8> = ReorderBuffer::new(10);
        assert_eq!(
            rb.insert(14, 0),
            Err(ReorderError::WindowExceeded {
                seq: 14,
                expected: 10
            })
        );
        assert_eq!(rb.insert(13, 0), Ok(Inserted::Buffered));
    }

    #[test]
    fn degradation_keeps_at_least_one_lane_and_recovers() {
        let mut m = LaneManager::new(4, POLICY);
        m.stats_mut(1).unwrap().samples = 10;
        m.stats_mut(1).unwrap().errors = 5; // 333_333 ppm, far above limit
        assert_eq!(m.evaluate(), Some(LaneChange::Degraded(1)));
        assert!(!m.active().contains(1));
        assert_eq!(m.active().count(), 3);
        assert_eq!(m.reinstate(1), Some(LaneChange::Recovered(1)));
        assert!(m.active().contains(1));
    }

    #[test]
    fn last_lane_is_never_removed() {
        let mut m = LaneManager::new(1, POLICY);
        let s = m.stats_mut(0).unwrap();
        s.samples = 10;
        s.errors = 10;
        assert_eq!(m.evaluate(), None);
        assert_eq!(m.active().count(), 1);
        assert_eq!(m.control_lanes(), LaneMask::all(1));
    }

    #[test]
    fn stats_track_latency_and_jitter() {
        let mut s = LaneStats::default();
        s.record_delivery(100, 0);
        s.record_delivery(200, 3);
        s.record_delivery(100, 1);
        assert_eq!(s.mean_latency_ns(), 133);
        assert_eq!(s.max_reorder_distance, 3);
        assert!(s.jitter_ns > 0);
    }
}
