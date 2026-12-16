<!-- SPDX-License-Identifier: MIT OR Apache-2.0 -->
# Changelog

All notable changes to `tpt-tachyon-link`. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and the crate uses
semantic versioning.

## [Unreleased]

### Added
- `credit`: per-VC `CreditTable` with consume, restore and bounds checks, and the `CREDIT` body codec.
- `scheduler`: fixed-capacity `Schedule` and `Plan`, with region ordering, slot timing, guard bands, and `slot_at` lookup.
- `lane`: `LaneMask`, `stripe_lane`, `LaneStats`, `LanePolicy`, `LaneManager` (degrade and reinstate, never the last lane), `ReorderBuffer<N, T>`.
- `retry`: `RetryTracker<N>` with retransmit interval, attempt budget, deadline, and `WireCode` on failure.
- `ordering`: `OrderTracker` with fence masks over virtual channels.
- `clock`: `DriftEstimator` (ppm from two sync samples).
- `training`: link state machine with RESET from any state.
- `auth`: placeholder keyed tag and 64-entry `ReplayWindow` (not cryptographic).
- `fec`: `FecModel` cost model.
- Property tests for reorder and credit invariants (`proptest`).

### Known limitations
- No master clock or sync-cell generation yet.
- R4 control duplication is not yet exercised by the simulator.
- The placeholder MAC must be replaced in Phase 2.
