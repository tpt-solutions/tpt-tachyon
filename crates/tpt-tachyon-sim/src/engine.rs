// SPDX-License-Identifier: MIT OR Apache-2.0
//! Slotted, credit-limited link simulation.
//!
//! Model summary (every figure is simulated):
//! * Cells are created from messages in issue order and queued per virtual
//!   channel. Each transmission consumes one credit on its VC; the credit
//!   returns when the cell is delivered or abandoned (spec §16).
//! * A strict-priority arbiter picks the lowest-numbered VC with a ready cell
//!   and a credit available (spec §18, VC isolation).
//! * Lanes are chosen by round-robin striping over the lanes active at the
//!   time (spec §11.1). Each lane carries one cell per slot; transmission
//!   starts on a slot boundary and skips obstructions (spec §15).
//! * Propagation = base latency + per-lane skew + uniform jitter.
//! * Cells are corrupted with probability `1 - (1 - BER)^bits`, and lost with
//!   the configured loss probability or when a lane dies or an obstruction
//!   overlaps transit.
//! * R0 delivers corrupted cells unchecked. R1 drops them. R2/R3/R4 retransmit
//!   up to `retry_limit` times, then fail. R3/R4 deliver each VC in order.

use std::cmp::Reverse;
use std::collections::{BinaryHeap, VecDeque};

use tpt_tachyon_core::cell::CellSize;
use tpt_tachyon_core::session::ReliabilityMode;
use tpt_tachyon_link::credit::CreditTable;
use tpt_tachyon_link::fec::FecModel;
use tpt_tachyon_link::lane::{stripe_lane, LaneMask};

use crate::channel::Faults;
use crate::config::LinkConfig;
use crate::phy::{Phy, SimPhy};
use crate::trace::{TraceEvent, TraceKind};

/// One application message to move across the link.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Message {
    /// Time the application issues the message, ns.
    pub issue_ns: u64,
    /// Message size in bytes.
    pub bytes: u64,
    /// Virtual channel.
    pub vc: u8,
    /// Reliability mode.
    pub rel: ReliabilityMode,
    /// Extra time added to the completion latency (e.g. a request round trip), ns.
    pub completion_extra_ns: u64,
}

/// Summed component latency across all transmissions, ns.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Breakdown {
    /// Waiting for a free lane.
    pub queue_ns: u64,
    /// Waiting for a slot boundary or an obstruction to clear.
    pub slot_ns: u64,
    /// Serialisation on the lane.
    pub serialization_ns: u64,
    /// Propagation, skew and jitter.
    pub propagation_ns: u64,
    /// Retransmission round trips.
    pub retry_ns: u64,
    /// Waiting in the reorder stage for earlier cells (R3/R4).
    pub reorder_ns: u64,
}

/// Counters for a run.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Stats {
    /// Cells created.
    pub cells: u64,
    /// Transmissions including retransmissions.
    pub transmissions: u64,
    /// Retransmissions.
    pub retries: u64,
    /// Cells that arrived out of order in an unordered mode.
    pub ordering_violations: u64,
    /// Times the sender stalled waiting for credit.
    pub credit_stalls: u64,
    /// Cells lost and not recovered (R0/R1).
    pub lost_cells: u64,
    /// Cells abandoned after the retry budget (R2/R3/R4).
    pub failed_cells: u64,
    /// Cells delivered with an undetected bit error (R0 only).
    pub corrupt_delivered: u64,
    /// Per-component latency sums.
    pub breakdown: Breakdown,
}

/// Outcome of one message.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MessageResult {
    /// Issue-to-completion latency, ns (includes `completion_extra_ns`).
    pub latency_ns: u64,
    /// Message size in bytes.
    pub bytes: u64,
    /// Every cell was delivered (no loss or failure).
    pub complete: bool,
}

/// Full result of a run.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Outcome {
    /// Per-message results in input order.
    pub messages: Vec<MessageResult>,
    /// Run counters.
    pub stats: Stats,
    /// Earliest issue time, ns.
    pub first_issue_ns: u64,
    /// Latest completion time, ns.
    pub last_done_ns: u64,
    /// Cell size used, bytes.
    pub cell_bytes: usize,
    /// Payload bytes per cell.
    pub max_payload: usize,
    /// Configured lane count.
    pub lanes: u8,
    /// Event trace, if requested.
    pub trace: Vec<TraceEvent>,
}

#[derive(Clone, Copy, Debug)]
struct Cell {
    msg: usize,
    vc: u8,
    seq: u32,
    ready: u64,
    rel: ReliabilityMode,
}

#[derive(Clone, Copy, Debug)]
enum Fate {
    Delivered { at: u64, corrupt: bool },
    Dropped { at: u64 },
    Failed { at: u64 },
}

struct Sim<'a> {
    cfg: &'a LinkConfig,
    phy: SimPhy<'a>,
    faults: &'a Faults,
    rng: crate::rng::Rng,
    lane_free: [u64; 8],
    tx_counter: u32,
    cell_bytes: usize,
    fec: FecModel,
    record: bool,
    trace: Vec<TraceEvent>,
}

fn align_up(t: u64, stride: u64) -> u64 {
    if stride == 0 {
        t
    } else {
        t.div_ceil(stride) * stride
    }
}

impl Sim<'_> {
    fn active_lanes(&self, t: u64) -> LaneMask {
        let mut mask = LaneMask::all(self.cfg.lanes);
        for lane in 0..self.cfg.lanes {
            if self.faults.failed_by(lane, t) {
                mask = mask.without(lane);
            }
        }
        mask
    }

    fn next_open_slot(&self, t: u64) -> u64 {
        let stride = u64::from(self.cfg.slot_ns) + u64::from(self.cfg.guard_ns);
        let mut s = align_up(t, stride);
        while let Some(end) = self.faults.obstruction_end(s) {
            s = align_up(end, stride);
        }
        s
    }

    fn wire_bits(&self) -> f64 {
        (self.fec.wire_bytes(self.cell_bytes) * 8) as f64
    }

    fn corrupt_probability(&self) -> f64 {
        let ber = (self.cfg.ber * self.faults.ber_multiplier).min(1.0);
        if ber <= 0.0 {
            0.0
        } else {
            1.0 - (1.0 - ber).powf(self.wire_bits())
        }
    }

    fn push_trace(&mut self, t_ns: u64, lane: u8, cell: &Cell, attempt: u8, kind: TraceKind) {
        if self.record {
            self.trace.push(TraceEvent {
                t_ns,
                lane,
                vc: cell.vc,
                seq: cell.seq,
                attempt,
                kind,
            });
        }
    }

    /// Sends one cell, retransmitting as the reliability mode allows.
    fn transmit(&mut self, cell: &Cell, st: &mut Stats) -> Fate {
        let mut ready = cell.ready;
        let mut attempt: u8 = 0;
        let pe = self.corrupt_probability();
        loop {
            let mask = self.active_lanes(ready);
            let Some(lane) = stripe_lane(self.tx_counter, mask) else {
                st.lost_cells += 1;
                return Fate::Dropped { at: ready };
            };
            self.tx_counter = self.tx_counter.wrapping_add(1);
            let l = usize::from(lane);
            let start0 = ready.max(self.lane_free[l]);
            let start = self.next_open_slot(start0);
            let rate = self.phy.rate_gbps() * self.faults.rate_factor(start);
            let ser = (self.wire_bits() / rate).ceil() as u64;
            self.lane_free[l] = start + ser;
            let jitter = self.rng.below(self.phy.jitter_ns() + 1);
            let skew = self.phy.lane_skew_ns(lane);
            let prop = self.phy.base_latency_ns() + skew + jitter;
            // Receiver clock error: the arrival is stamped by a clock that runs
            // `clock_drift_ppm` fast, so the timestamp is scaled by that error.
            let true_arrival = start + ser + prop;
            let drift = ((true_arrival as f64) * self.cfg.clock_drift_ppm / 1e6).round() as i64;
            let arrival = u64::try_from(true_arrival as i64 + drift)
                .unwrap_or(0)
                .max(start + ser);

            st.transmissions += 1;
            st.breakdown.queue_ns += start0 - ready;
            st.breakdown.slot_ns += start - start0;
            st.breakdown.serialization_ns += ser;
            st.breakdown.propagation_ns += prop;
            self.push_trace(start, lane, cell, attempt, TraceKind::Tx);

            let lost = self.rng.unit() < self.cfg.loss_probability
                || self.faults.lane_failed_in(lane, start, arrival)
                || self.faults.obstructed_in(start, arrival);
            let corrupt = !lost && self.rng.unit() < pe;
            if lost {
                self.push_trace(arrival, lane, cell, attempt, TraceKind::Lost);
            } else if corrupt {
                self.push_trace(arrival, lane, cell, attempt, TraceKind::Corrupt);
            } else {
                self.push_trace(arrival, lane, cell, attempt, TraceKind::Rx);
            }

            if !lost && !corrupt {
                return Fate::Delivered {
                    at: arrival,
                    corrupt: false,
                };
            }
            if corrupt && cell.rel == ReliabilityMode::R0 {
                // R0 carries no CRC: the bad cell is delivered and counted.
                return Fate::Delivered {
                    at: arrival,
                    corrupt: true,
                };
            }
            if matches!(cell.rel, ReliabilityMode::R0 | ReliabilityMode::R1) {
                st.lost_cells += 1;
                return Fate::Dropped { at: arrival };
            }
            if attempt >= self.cfg.retry_limit {
                st.failed_cells += 1;
                self.push_trace(arrival, lane, cell, attempt, TraceKind::Fail);
                return Fate::Failed { at: arrival };
            }
            attempt += 1;
            st.retries += 1;
            let rtt = self.cfg.rtt_ns();
            st.breakdown.retry_ns += rtt;
            self.push_trace(arrival, lane, cell, attempt, TraceKind::Retry);
            ready = arrival + rtt;
        }
    }
}

/// Runs the simulation over `messages` (any order; they are sorted by issue time).
///
/// # Errors
/// Returns a message if the configuration is invalid.
pub fn simulate(
    cfg: &LinkConfig,
    faults: &Faults,
    messages: &[Message],
    record_trace: bool,
) -> Result<Outcome, String> {
    cfg.validate()?;
    let size = CellSize::from_len(usize::from(cfg.cell_size)).map_err(|e| format!("{e:?}"))?;
    let fec = if cfg.fec {
        FecModel {
            useful: 9,
            transmitted: 10,
            decode_ns: 50,
        }
    } else {
        FecModel::DISABLED
    };
    let max_payload = size.max_payload(0);

    let mut order: Vec<usize> = (0..messages.len()).collect();
    order.sort_by_key(|&i| (messages[i].issue_ns, i));

    // Build cells per VC in issue order.
    let mut cells: Vec<Cell> = Vec::new();
    let mut seq_counter = [0u32; 16];
    for &mi in &order {
        let m = messages[mi];
        if usize::from(m.vc) >= 16 {
            return Err(format!("message {mi}: vc {} out of range", m.vc));
        }
        let n = m.bytes.div_ceil(max_payload as u64).max(1);
        for _ in 0..n {
            let vc = m.vc as usize;
            cells.push(Cell {
                msg: mi,
                vc: m.vc,
                seq: seq_counter[vc],
                ready: m.issue_ns,
                rel: m.rel,
            });
            seq_counter[vc] += 1;
        }
    }

    let phy = SimPhy::new(cfg);
    let mut sim = Sim {
        cfg,
        phy,
        faults,
        rng: crate::rng::Rng::new(cfg.seed),
        lane_free: [0; 8],
        tx_counter: 0,
        cell_bytes: size.bytes(),
        fec,
        record: record_trace,
        trace: Vec::new(),
    };
    let mut st = Stats {
        cells: cells.len() as u64,
        ..Stats::default()
    };
    let mut credits = CreditTable::uniform(cfg.retry_window_cells);
    let mut returns: BinaryHeap<Reverse<(u64, u8)>> = BinaryHeap::new();
    let mut queues: Vec<VecDeque<usize>> = (0..16).map(|_| VecDeque::new()).collect();
    for (i, c) in cells.iter().enumerate() {
        queues[usize::from(c.vc)].push_back(i);
    }

    let n_msgs = messages.len();
    let mut msg_remaining: Vec<u64> = vec![0; n_msgs];
    for c in &cells {
        msg_remaining[c.msg] += 1;
    }
    let mut msg_done: Vec<u64> = vec![0; n_msgs];
    let mut msg_complete: Vec<bool> = vec![true; n_msgs];
    let mut vc_last_delivery = [0u64; 16];
    let mut vc_max_arrival = [0u64; 16];

    let mut t: u64 = 0;
    let mut left = cells.len();
    while left > 0 {
        while let Some(Reverse((when, vc))) = returns.peek().copied() {
            if when > t {
                break;
            }
            returns.pop();
            let _ = credits.restore(u16::from(vc), 1);
        }

        let mut pick: Option<usize> = None;
        let mut credit_blocked = false;
        let mut next_ready = u64::MAX;
        for (vc, queue) in queues.iter().enumerate() {
            let Some(&ci) = queue.front() else {
                continue;
            };
            let ready = cells[ci].ready;
            if ready > t {
                next_ready = next_ready.min(ready);
                continue;
            }
            if credits.available(vc as u16).unwrap_or(0) > 0 {
                pick = Some(vc);
                break;
            }
            credit_blocked = true;
        }

        let Some(vc) = pick else {
            if credit_blocked {
                st.credit_stalls += 1;
            }
            let next_return = returns.peek().map(|r| r.0 .0).unwrap_or(u64::MAX);
            let next = next_ready.min(next_return);
            if next == u64::MAX || next <= t {
                // Nothing can progress; abandon the rest rather than spin.
                break;
            }
            t = next;
            continue;
        };

        let ci = queues[vc].pop_front().expect("picked VC has a head");
        credits
            .try_consume(vc as u16, 1)
            .expect("credit checked above");
        let cell = cells[ci];
        let fate = sim.transmit(&cell, &mut st);
        left -= 1;
        let v = usize::from(cell.vc);
        let ordered = matches!(cell.rel, ReliabilityMode::R3 | ReliabilityMode::R4);
        let (at, deliver_at, ok) = match fate {
            Fate::Delivered { at, corrupt } => {
                if corrupt {
                    st.corrupt_delivered += 1;
                }
                if at < vc_max_arrival[v] && !ordered {
                    st.ordering_violations += 1;
                }
                vc_max_arrival[v] = vc_max_arrival[v].max(at);
                let deliver = if ordered {
                    let d = at.max(vc_last_delivery[v]);
                    st.breakdown.reorder_ns += d - at;
                    vc_last_delivery[v] = d;
                    d
                } else {
                    at
                };
                if sim.record {
                    sim.trace.push(TraceEvent {
                        t_ns: deliver,
                        lane: 0,
                        vc: cell.vc,
                        seq: cell.seq,
                        attempt: 0,
                        kind: TraceKind::Deliver,
                    });
                }
                (at, deliver, true)
            }
            Fate::Dropped { at } => {
                if ordered {
                    vc_last_delivery[v] = vc_last_delivery[v].max(at);
                }
                (at, at, false)
            }
            Fate::Failed { at } => {
                if ordered {
                    vc_last_delivery[v] = vc_last_delivery[v].max(at);
                }
                (at, at, false)
            }
        };
        returns.push(Reverse((at + phy.base_latency_ns(), cell.vc)));
        msg_done[cell.msg] = msg_done[cell.msg].max(deliver_at);
        if !ok {
            msg_complete[cell.msg] = false;
        }
        msg_remaining[cell.msg] -= 1;
    }

    let mut results = Vec::with_capacity(n_msgs);
    let mut first_issue = u64::MAX;
    let mut last_done = 0u64;
    for (i, m) in messages.iter().enumerate() {
        first_issue = first_issue.min(m.issue_ns);
        let done = msg_done[i].max(m.issue_ns);
        last_done = last_done.max(done);
        results.push(MessageResult {
            latency_ns: done - m.issue_ns + m.completion_extra_ns,
            bytes: m.bytes,
            complete: msg_complete[i] && msg_remaining[i] == 0,
        });
    }
    Ok(Outcome {
        messages: results,
        stats: st,
        first_issue_ns: if n_msgs == 0 { 0 } else { first_issue },
        last_done_ns: last_done,
        cell_bytes: size.bytes(),
        max_payload,
        lanes: cfg.lanes,
        trace: sim.trace,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn msg(issue_ns: u64, bytes: u64, vc: u8, rel: ReliabilityMode) -> Message {
        Message {
            issue_ns,
            bytes,
            vc,
            rel,
            completion_extra_ns: 0,
        }
    }

    #[test]
    fn clean_link_delivers_everything_in_order() {
        let cfg = LinkConfig {
            ber: 0.0,
            jitter_ns: 0,
            lane_skew_ns: vec![],
            ..LinkConfig::default()
        };
        let msgs = [
            msg(0, 4096, 2, ReliabilityMode::R3),
            msg(100, 64, 0, ReliabilityMode::R4),
        ];
        let out = simulate(&cfg, &Faults::none(), &msgs, false).unwrap();
        assert!(out.messages.iter().all(|m| m.complete));
        assert_eq!(out.stats.retries, 0);
        assert_eq!(out.stats.ordering_violations, 0);
        assert_eq!(out.stats.lost_cells, 0);
    }

    #[test]
    fn same_seed_gives_identical_outcome() {
        let cfg = LinkConfig {
            ber: 1e-5,
            ..LinkConfig::default()
        };
        let msgs: Vec<Message> = (0..50)
            .map(|i| msg(i * 1000, 4096, 2, ReliabilityMode::R2))
            .collect();
        let a = simulate(&cfg, &Faults::none(), &msgs, true).unwrap();
        let b = simulate(&cfg, &Faults::none(), &msgs, true).unwrap();
        assert_eq!(a, b);
    }

    #[test]
    fn retries_recover_corruption_in_r2_but_r0_delivers_bad_cells() {
        let cfg = LinkConfig {
            ber: 1e-4,
            ..LinkConfig::default()
        };
        let r2: Vec<Message> = (0..20)
            .map(|i| msg(i * 5000, 2048, 2, ReliabilityMode::R2))
            .collect();
        let out = simulate(&cfg, &Faults::none(), &r2, false).unwrap();
        assert!(out.stats.retries > 0);
        assert!(out
            .messages
            .iter()
            .all(|m| m.complete || out.stats.failed_cells > 0));

        let r0: Vec<Message> = (0..20)
            .map(|i| msg(i * 5000, 2048, 4, ReliabilityMode::R0))
            .collect();
        let out0 = simulate(&cfg, &Faults::none(), &r0, false).unwrap();
        assert_eq!(out0.stats.retries, 0);
        assert!(out0.stats.corrupt_delivered > 0);
    }

    #[test]
    fn credit_window_limits_outstanding_cells() {
        let cfg = LinkConfig {
            retry_window_cells: 2,
            ber: 0.0,
            ..LinkConfig::default()
        };
        let msgs = [msg(0, 256 * 40, 2, ReliabilityMode::R3)];
        let out = simulate(&cfg, &Faults::none(), &msgs, false).unwrap();
        assert!(out.stats.credit_stalls > 0);
        assert!(out.messages[0].complete);
    }

    #[test]
    fn receiver_clock_drift_scales_arrival_timestamps() {
        let run = |ppm: f64| {
            let cfg = LinkConfig {
                ber: 0.0,
                jitter_ns: 0,
                lane_skew_ns: vec![],
                clock_drift_ppm: ppm,
                ..LinkConfig::default()
            };
            let msgs = [msg(0, 256 * 40, 2, ReliabilityMode::R3)];
            simulate(&cfg, &Faults::none(), &msgs, false)
                .unwrap()
                .last_done_ns
        };
        let base = run(0.0);
        assert_eq!(
            run(0.0),
            base,
            "zero drift must be deterministic and unchanged"
        );
        assert!(
            run(1000.0) > base,
            "a fast receiver clock stamps later arrivals"
        );
        assert!(
            run(-1000.0) < base,
            "a slow receiver clock stamps earlier arrivals"
        );
    }

    #[test]
    fn vc0_is_not_starved_by_bulk_traffic() {
        let cfg = LinkConfig {
            ber: 0.0,
            jitter_ns: 0,
            lane_skew_ns: vec![],
            ..LinkConfig::default()
        };
        // Bulk VC2 transfer issued first; a small VC0 control message issued at the same time.
        let msgs = [
            msg(0, 1 << 20, 2, ReliabilityMode::R2),
            msg(0, 64, 0, ReliabilityMode::R4),
        ];
        let out = simulate(&cfg, &Faults::none(), &msgs, false).unwrap();
        let control = out.messages[1].latency_ns;
        let bulk = out.messages[0].latency_ns;
        // Control waits at most one slot plus propagation and serialisation.
        assert!(control < 2_000, "control latency {control} ns");
        assert!(
            bulk > 50 * control,
            "bulk {bulk} ns should dwarf control {control} ns"
        );
    }

    #[test]
    fn lane_failure_is_survived_by_striping_over_remaining_lanes() {
        let cfg = LinkConfig {
            ber: 0.0,
            ..LinkConfig::default()
        };
        let faults = Faults {
            lane_failures: vec![(3, 0)],
            ..Faults::none()
        };
        let msgs = [msg(0, 8192, 2, ReliabilityMode::R3)];
        let out = simulate(&cfg, &faults, &msgs, false).unwrap();
        assert!(out.messages[0].complete);
        assert_eq!(out.stats.lost_cells, 0);
    }
}
