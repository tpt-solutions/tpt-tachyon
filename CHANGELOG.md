<!-- SPDX-License-Identifier: MIT OR Apache-2.0 -->
# Changelog

All notable changes are listed here. Format follows Keep a Changelog. The
project uses semantic versioning for crates, and the wire version is tracked separately
in `ProtocolVersion` (currently 0.1).

## [Unreleased]

### Added
- SYNC opcode (`0x0004`, control cell, decision D-15) and `MasterClock` in `tpt-tachyon-link` for the master side of the clock model.
- `tachyonctl profile attach` runs a write/read-back and DMA check against the simulated device. `link status` reports the configured clock drift.
- Decisions D-14 to D-20 recorded in `docs/spec-decisions.md` (recommended options adopted; see that file for status).
- Unit tests for core error mapping, sim PHY/RNG/API helpers and the FENCE body.
- Repository licensing: `LICENSE-MIT`, `LICENSE-APACHE`, README licence section, SPDX headers on all Rust sources, `deny.toml`.
- Workspace layout, toolchain pin, rustfmt and clippy configuration, CI workflow.
- `tpt-tachyon-core`: cell format (D-01), CRC-32 (D-03), opcode table (D-04), cell sizes (D-05), session contract and negotiation (D-06), error and wire codes. Property tests, schema test, cell-decoder fuzz target.
- `tpt-tachyon-link`: credits, superframe schedule, lane striping and health, reorder buffer, retry window, ordering tracker, clock drift estimator, training state machine, placeholder control-plane auth (not cryptographic), FEC cost model.
- `tpt-tachyon-transaction`: pending-transaction table with timeout completions, read and write tracking, DMA descriptor and chunking, fence payloads, stream receiver, doorbell and interrupt bodies.
- `tpt-tachyon-sim`: deterministic simulator with YAML configs, nine workloads, fault injection, reports and draft trace format. Binary `tpt-tachyon-sim`.
- `tachyon-bench`, `tachyon-trace`, `tachyonctl` command-line tools.
- `tpt-tachyon-eth-bridge`: Phase 1 `eth-bridge` PHY over UDP (one socket per lane), session handshake with contract exchange, credit flow control, per-VC reordering. Example: `loopback`.
- Session-contract wire codec (33 bytes), payload-CRC rule per reliability mode (D-12, D-13).
- Simulator: PHY trait (`Phy`, `SimPhy`), VC-isolation test, `report` command for a static HTML dashboard.
- `benchmarks/results/` recorded from `scripts/run-benchmarks.sh`.
- Property tests for the reorder buffer and credit table; golden header vector computed independently with zlib.
- TLA+ models of credits/retry/reorder, ordering and link state (not yet model-checked), and an invariant map.
- Documentation: spec decisions, architecture, latency budget, reliability modes, lane bonding, host integration, trace format, roadmap, SPEC.md.

- `tpt-tachyon-link`: SYNC-cell codec and `SlaveClock` (drift-corrected local-to-master time); `telemetry` module; property tests mirroring the invariants in `formal/invariants` (`tests/invariants.rs`).
- `tpt-tachyon-sim`: `clock_drift_ppm` receiver clock error (default 0); trace parser enforces the final v1 format (`docs/trace-format.md`).
- `tpt-tachyon-eth-bridge`: placeholder-tag `auth` mode with per-VC replay windows; `reset`, `close` and reconnect with session generations; `link_state` and `telemetry`; `timing` example measuring host sleep overshoot and loopback round trip.
- `tpt-tachyon-runtime` (new): userspace runtime with remote buffers, stream, DMA, doorbells and interrupts over the eth-bridge, and a simulated device endpoint.
- `tpt-tachyon-daemon` (new): `tachyond serve`, a session prototype with a self-test loop and status output.
- Documentation: `docs/timing-and-transports.md` (measured host timing and the raw-Ethernet licensing decision); trace format v1 marked final.

### Fixed
- eth-bridge: a stream cell read in the same poll as the peer's PING was dropped; cells from a previous session could be accepted after a reset; a stray stream cell could abort a handshake.

### Not yet
- Retransmission over a real transport (open decision D-14), raw Ethernet, hardware PHYs and profiles, cryptographic security (placeholder only), TLC runs, release tag `v0.1.0`.
