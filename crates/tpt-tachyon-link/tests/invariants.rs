// SPDX-License-Identifier: MIT OR Apache-2.0
//! Property tests that mirror the invariants in `formal/invariants/README.md`.
//!
//! Each test states the invariant, then checks the implementation against a
//! small independent model. These run on stable Rust. The TLA+ predicates with
//! the same names are checked by TLC once it is run (see formal/state_machine/README.md).

use proptest::prelude::*;
use tpt_tachyon_link::credit::{CreditTable, NUM_VCS};
use tpt_tachyon_link::lane::{LaneManager, LanePolicy};
use tpt_tachyon_link::ordering::{Kind, OrderTracker};
use tpt_tachyon_link::retry::{RetryAction, RetryPolicy, RetryTracker};

// Invariant: no data cell is sent without sufficient credits (`CreditConservation`).
// Model: a bank of `limit` credits; sends must succeed exactly while credits remain.
proptest! {
    #[test]
    fn no_send_without_credit(limit in 0u16..8, sends in 0u16..40) {
        let mut t = CreditTable::uniform(limit);
        let mut sent = 0u16;
        for _ in 0..sends {
            if t.try_consume(0, 1).is_ok() {
                sent += 1;
            }
        }
        prop_assert_eq!(sent, limit.min(sends));
        prop_assert_eq!(t.available(0).unwrap(), limit - sent);
    }
}

// Invariant: VC isolation at the credit layer. Consuming or restoring credits on
// one VC never changes another VC's balance, so bulk traffic cannot take VC 0's credits.
proptest! {
    #[test]
    fn credit_changes_stay_on_their_vc(
        ops in prop::collection::vec((0u16..NUM_VCS as u16, 0u16..4, any::<bool>()), 0..120),
    ) {
        let mut t = CreditTable::uniform(5);
        for (vc, n, consume) in ops {
            let before: Vec<u16> = (0..NUM_VCS as u16).map(|v| t.available(v).unwrap()).collect();
            if consume {
                let _ = t.try_consume(vc, n);
            } else {
                let _ = t.restore(vc, n);
            }
            for v in 0..NUM_VCS as u16 {
                if v != vc {
                    prop_assert_eq!(t.available(v).unwrap(), before[usize::from(v)]);
                }
            }
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct ModelTxn {
    id: u64,
    vc: u8,
    kind: Kind,
    issue_no: u64,
}

// Invariants: a fenced transaction cannot pass earlier incomplete transactions
// (`FenceNotPassed`, `FenceNotPassedEarlier`), and later traffic cannot pass a
// fence that covers its VC. The model implements the rules of spec §17 directly.
fn model_blocked(pending: &[ModelTxn], e: &ModelTxn) -> bool {
    pending.iter().filter(|x| x.issue_no < e.issue_no).any(|x| {
        let earlier_fence_blocks =
            matches!(x.kind, Kind::Fence { mask } if mask & (1 << e.vc) != 0);
        let fence_passes_work = matches!(e.kind, Kind::Fence { mask } if mask & (1 << x.vc) != 0);
        earlier_fence_blocks || fence_passes_work
    })
}

proptest! {
    #[test]
    fn fences_order_work_as_the_model_says(
        ops in prop::collection::vec(
            (any::<bool>(), 0u8..6, any::<bool>(), 0u16..64, any::<u8>()),
            0..150,
        ),
    ) {
        let mut tracker = OrderTracker::new();
        let mut model: Vec<ModelTxn> = Vec::new();
        let mut next_id = 0u64;
        let mut issue_no = 0u64;
        for (issue, vc, fence, mask, pick) in ops {
            if issue {
                let kind = if fence { Kind::Fence { mask } } else { Kind::Normal };
                match tracker.issue(next_id, vc, kind) {
                    Ok(()) => {
                        model.push(ModelTxn { id: next_id, vc, kind, issue_no });
                        issue_no += 1;
                    }
                    Err(_) => {
                        // Only a full tracker may refuse; the model has no other limit.
                        prop_assert_eq!(model.len(), 64);
                    }
                }
                next_id += 1;
            } else if !model.is_empty() {
                let idx = usize::from(pick) % model.len();
                let target = model[idx];
                let expect_blocked = model_blocked(&model, &target);
                let got = tracker.complete(target.id);
                if expect_blocked {
                    prop_assert!(got.is_err(), "completed {:?} despite an ordering rule", target);
                } else {
                    prop_assert!(got.is_ok(), "{:?} should be free to complete", target);
                    model.remove(idx);
                }
            }
            prop_assert_eq!(tracker.pending(), model.len());
        }
    }
}

// Invariant: a reliable channel reports failure rather than silently dropping
// (`InOrderOrFailure`, `AllResolvedAtEnd`). Every tracked sequence number ends
// either acknowledged or with exactly one `Fail`, and no acknowledged sequence
// number is ever failed.
proptest! {
    #[test]
    fn every_sequence_is_acked_or_failed_exactly_once(
        acked in prop::collection::vec(any::<bool>(), 8),
        rto in 1u64..20,
        max_retransmits in 0u8..4,
    ) {
        let policy = RetryPolicy { rto_ticks: rto, max_retransmits, deadline_ticks: 200 };
        let mut tracker: RetryTracker<8> = RetryTracker::new(policy);
        for seq in 0u32..8 {
            tracker.track(seq, 0).unwrap();
        }
        for (seq, &a) in acked.iter().enumerate() {
            if a {
                prop_assert!(tracker.ack(seq as u32));
            }
        }
        let mut failed = [0u32; 8];
        let mut out = [RetryAction::Retransmit { seq: 0, attempt: 0 }; 8];
        let mut now = 0u64;
        while tracker.outstanding() > 0 && now < 10_000 {
            now += 1;
            let n = tracker.poll(now, &mut out);
            for action in &out[..n] {
                if let RetryAction::Fail { seq, .. } = action {
                    failed[*seq as usize] += 1;
                }
            }
        }
        prop_assert_eq!(tracker.outstanding(), 0);
        for seq in 0..8 {
            if acked[seq] {
                prop_assert_eq!(failed[seq], 0, "acknowledged seq {} was failed", seq);
            } else {
                prop_assert_eq!(failed[seq], 1, "seq {} must fail exactly once", seq);
            }
        }
    }
}

// Invariant: control cells remain valid during data-lane degradation. The last
// active lane is never removed, and control duplication always has a live lane.
proptest! {
    #[test]
    fn at_least_one_lane_survives_degradation(
        ops in prop::collection::vec((0u8..4, any::<bool>(), 0u64..4000, any::<bool>()), 0..300),
    ) {
        let policy = LanePolicy { max_error_ppm: 1_000, max_jitter_ns: 500, min_samples: 1 };
        let mut lanes = LaneManager::new(4, policy);
        for (lane, error, latency, reinstate) in ops {
            if reinstate {
                let _ = lanes.reinstate(lane);
            } else if let Some(stats) = lanes.stats_mut(lane) {
                if error {
                    stats.record_error();
                } else {
                    stats.record_delivery(latency, 0);
                }
            }
            let _ = lanes.evaluate();
            prop_assert!(lanes.active().count() >= 1);
            prop_assert!(lanes.control_lanes().count() >= 1);
        }
    }
}
