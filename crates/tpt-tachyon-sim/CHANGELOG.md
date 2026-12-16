<!-- SPDX-License-Identifier: MIT OR Apache-2.0 -->
# Changelog

All notable changes to `tpt-tachyon-sim`. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and the crate uses
semantic versioning.

## [Unreleased]

### Added
- Deterministic discrete-time engine: slotted transmission, lanes, propagation with skew and jitter, BER and loss, credits, strict VC arbitration, retry, in-order delivery for R3 and R4.
- YAML configuration with `deny_unknown_fields` and range validation.
- Nine named workloads and fault injection (obstruction, lane failure, BER multiplier, throttling).
- `Report` with the spec §31 fields and a per-component breakdown; `html_dashboard` for a static report.
- Draft v1 text trace format (`trace::format`, `trace::parse`).
- `Phy` trait with `SimPhy`, and the `PhyProfile` list.
- `run_workload`, `run_latency` and `run_dma` entry points, and argument parsers.
- `tpt-tachyon-sim` command line: `run`, `report`, `list-workloads`, `phy-profiles`.
- Tests: determinism, retry, corruption, credit window, lane failure, VC isolation, config validation, trace round trip.

### Known limitations
- Clock drift is not simulated.
- PHY and MAC processing latency are zero.
- Only the `sim` PHY is implemented.
