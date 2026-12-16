// SPDX-License-Identifier: MIT OR Apache-2.0
//! Bounded retry window with deadline expiry (spec §14 R2/R3, decision D-09).
//!
//! The sender tracks outstanding cells. On each poll it asks for
//! retransmission at the retransmit interval, and fails a cell when its
//! attempt budget or deadline is exhausted. Duplicate suppression on the
//! receive side is provided by [`crate::lane::ReorderBuffer`].

use tpt_tachyon_core::error::WireCode;

/// Retry parameters.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RetryPolicy {
    /// Interval between retransmissions, in ticks.
    pub rto_ticks: u64,
    /// Retransmissions allowed after the original send.
    pub max_retransmits: u8,
    /// Hard deadline from first send, in ticks.
    pub deadline_ticks: u64,
}

/// Action the sender must take for a cell.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RetryAction {
    /// Retransmit the cell with this sequence number.
    Retransmit {
        /// Sequence number.
        seq: u32,
        /// Retransmission number (1-based).
        attempt: u8,
    },
    /// Give up on the cell and raise an ERROR with `code`.
    Fail {
        /// Sequence number.
        seq: u32,
        /// Wire error code to report.
        code: WireCode,
    },
}

/// Errors from the retry window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RetryError {
    /// `N` cells are already outstanding.
    WindowFull,
    /// Sequence is already outstanding.
    AlreadyTracked(u32),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Outstanding {
    seq: u32,
    first_tick: u64,
    last_tick: u64,
    retransmits: u8,
}

/// Fixed-capacity retry window of `N` outstanding cells.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RetryTracker<const N: usize> {
    policy: RetryPolicy,
    entries: [Option<Outstanding>; N],
}

impl<const N: usize> RetryTracker<N> {
    /// Creates an empty window.
    #[must_use]
    pub const fn new(policy: RetryPolicy) -> Self {
        Self {
            policy,
            entries: [None; N],
        }
    }

    /// Number of cells currently outstanding.
    #[must_use]
    pub fn outstanding(&self) -> usize {
        self.entries.iter().filter(|e| e.is_some()).count()
    }

    /// Starts tracking a cell sent at `now`.
    ///
    /// # Errors
    /// [`RetryError::WindowFull`] or [`RetryError::AlreadyTracked`].
    pub fn track(&mut self, seq: u32, now: u64) -> Result<(), RetryError> {
        if self.entries.iter().flatten().any(|e| e.seq == seq) {
            return Err(RetryError::AlreadyTracked(seq));
        }
        let slot = self
            .entries
            .iter_mut()
            .find(|e| e.is_none())
            .ok_or(RetryError::WindowFull)?;
        *slot = Some(Outstanding {
            seq,
            first_tick: now,
            last_tick: now,
            retransmits: 0,
        });
        Ok(())
    }

    /// Acknowledges a cell. Returns `false` if it was not outstanding.
    pub fn ack(&mut self, seq: u32) -> bool {
        for e in self.entries.iter_mut() {
            if matches!(e, Some(o) if o.seq == seq) {
                *e = None;
                return true;
            }
        }
        false
    }

    /// Evaluates all outstanding cells at `now`, writing actions into `out`.
    /// Returns the number of actions written. Cells that do not fit in `out`
    /// are left untouched and are evaluated on the next poll.
    pub fn poll(&mut self, now: u64, out: &mut [RetryAction]) -> usize {
        let mut n = 0;
        for e in self.entries.iter_mut() {
            if n == out.len() {
                break;
            }
            let Some(o) = e else { continue };
            let age = now.saturating_sub(o.first_tick);
            if age >= self.policy.deadline_ticks {
                out[n] = RetryAction::Fail {
                    seq: o.seq,
                    code: WireCode::Timeout,
                };
                *e = None;
                n += 1;
            } else if now.saturating_sub(o.last_tick) >= self.policy.rto_ticks {
                if o.retransmits >= self.policy.max_retransmits {
                    out[n] = RetryAction::Fail {
                        seq: o.seq,
                        code: WireCode::RetryExhausted,
                    };
                    *e = None;
                } else {
                    o.retransmits += 1;
                    o.last_tick = now;
                    out[n] = RetryAction::Retransmit {
                        seq: o.seq,
                        attempt: o.retransmits,
                    };
                }
                n += 1;
            }
        }
        n
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const P: RetryPolicy = RetryPolicy {
        rto_ticks: 10,
        max_retransmits: 2,
        deadline_ticks: 100,
    };

    #[test]
    fn acked_cells_are_never_retransmitted() {
        let mut t: RetryTracker<4> = RetryTracker::new(P);
        t.track(1, 0).unwrap();
        assert!(t.ack(1));
        let mut out = [RetryAction::Fail {
            seq: 0,
            code: WireCode::Timeout,
        }; 4];
        assert_eq!(t.poll(50, &mut out), 0);
    }

    #[test]
    fn retransmits_then_exhausts_budget() {
        let mut t: RetryTracker<4> = RetryTracker::new(P);
        t.track(7, 0).unwrap();
        let mut out = [RetryAction::Fail {
            seq: 0,
            code: WireCode::Timeout,
        }; 4];
        assert_eq!(t.poll(9, &mut out), 0);
        assert_eq!(t.poll(10, &mut out), 1);
        assert_eq!(out[0], RetryAction::Retransmit { seq: 7, attempt: 1 });
        assert_eq!(t.poll(20, &mut out), 1);
        assert_eq!(out[0], RetryAction::Retransmit { seq: 7, attempt: 2 });
        assert_eq!(t.poll(30, &mut out), 1);
        assert_eq!(
            out[0],
            RetryAction::Fail {
                seq: 7,
                code: WireCode::RetryExhausted
            }
        );
        assert_eq!(t.outstanding(), 0);
    }

    #[test]
    fn deadline_expiry_reports_timeout() {
        let p = RetryPolicy {
            rto_ticks: 1000,
            max_retransmits: 5,
            deadline_ticks: 50,
        };
        let mut t: RetryTracker<2> = RetryTracker::new(p);
        t.track(3, 0).unwrap();
        let mut out = [RetryAction::Fail {
            seq: 0,
            code: WireCode::Timeout,
        }; 2];
        assert_eq!(t.poll(50, &mut out), 1);
        assert_eq!(
            out[0],
            RetryAction::Fail {
                seq: 3,
                code: WireCode::Timeout
            }
        );
    }

    #[test]
    fn window_capacity_is_bounded() {
        let mut t: RetryTracker<1> = RetryTracker::new(P);
        t.track(1, 0).unwrap();
        assert_eq!(t.track(2, 0), Err(RetryError::WindowFull));
        assert_eq!(t.track(1, 0), Err(RetryError::AlreadyTracked(1)));
    }
}
