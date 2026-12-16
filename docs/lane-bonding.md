<!-- SPDX-License-Identifier: MIT OR Apache-2.0 -->
# Lane bonding

Spec §11. Implemented in `tpt-tachyon-link/src/lane.rs` (and `tpt-tachyon-sim` for timing).

- **Striping.** Cells are assigned round-robin over the active lanes by sequence number (`stripe_lane`).
- **Skew.** Each lane has a configured skew (`lane_skew_ns`) plus jitter. The receiver's reorder buffer (`ReorderBuffer<N, T>`) holds up to N cells ahead of the expected sequence. Its window is bounded, and it rejects cells beyond it (`WindowExceeded`).
- **Health.** `LaneStats` records latency, jitter (smoothed absolute change), error rate (ppm) and maximum reorder distance per lane.
- **Degradation.** `LaneManager::evaluate` removes at most one lane per call when its error rate or jitter exceeds `LanePolicy`. The last active lane is never removed, so control traffic always has a path.
- **Recovery.** `LaneManager::reinstate` adds a lane back and resets its statistics.
- **Control duplication.** R4 control cells are sent on every active lane (`control_lanes`).

The simulator's lane-failure workload shows a link surviving one lane loss with
zero lost cells (see the `lane_failure_is_survived_by_striping_over_remaining_lanes` test).
Real-lane skew and jitter are not measured yet; they need hardware (Phase 3).
