<!-- SPDX-License-Identifier: MIT OR Apache-2.0 -->
# Changelog

All notable changes are listed here. Format follows Keep a Changelog. The
project uses semantic versioning for crates, and the wire version is tracked separately
in `ProtocolVersion` (currently 0.1).

## [Unreleased]

### Added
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

### Not yet
- `tachyond` daemon, retransmission over real transport (open decision D-14), raw Ethernet, device profiles, hardware PHYs, security beyond the placeholder, TLC runs.
