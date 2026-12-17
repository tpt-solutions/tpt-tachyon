<!-- SPDX-License-Identifier: MIT OR Apache-2.0 -->
# tpt-tachyon

**Tachyon is a deterministic, short-range, high-bandwidth wireless interconnect.**
It is designed to make a wireless accelerator, storage or sensor module behave
like a local hardware endpoint rather than a network peer.

The name is aspirational. Tachyon does not mean faster-than-light communication.
Propagation still obeys physics. The optimisation target is everything around
propagation: MAC delay, serialisation, retransmission policy, parsing, buffering,
scheduling and OS overhead.

Not a Wi-Fi replacement. Not wireless system RAM. It is a short-range hardware
interconnect for known, paired devices. See `SPEC.md` (or `spec.txt`, the source of truth).

## Status

Draft v0.1. Research and architecture proposal. Phase 0 (specification and
simulator) is partly complete. See `ROADMAP.md`.

Crates live in `crates/` and tools in `tools/`. Each has its own README and CHANGELOG.

| Package | Binary | What it does |
|---|---|---|
| [`tpt-tachyon-core`](crates/tpt-tachyon-core/README.md) | | Cell format (40-byte header, CRC-32), opcodes, error codes, session contract. `no_std`. |
| [`tpt-tachyon-link`](crates/tpt-tachyon-link/README.md) | | Credits, superframe schedule, lane striping and health, reorder buffer, retry, ordering, clock drift, training state machine, FEC cost model. `no_std`. |
| [`tpt-tachyon-transaction`](crates/tpt-tachyon-transaction/README.md) | | Reads, non-posted writes, DMA descriptors and chunking, fences, streams, doorbells and interrupts. `no_std`. |
| [`tpt-tachyon-sim`](crates/tpt-tachyon-sim/README.md) | `tachyon-sim` | Deterministic simulator with YAML config, nine workloads, fault injection, metrics and a trace format. |
| [`tpt-tachyon-eth-bridge`](crates/tpt-tachyon-eth-bridge/README.md) | | Phase 1 `eth-bridge` PHY: cells over real UDP sockets (one per lane), session handshake, credits, reordering, placeholder-tag auth mode, reset and close. No retransmission yet (D-14). |
| [`tpt-tachyon-runtime`](crates/tpt-tachyon-runtime/README.md) | | Phase 1 userspace runtime: remote buffers, stream, DMA, doorbells and interrupts over the eth-bridge, with a simulated device endpoint. |
| [`tpt-tachyon-profile-accel`](crates/tpt-tachyon-profile-accel/README.md) | | Placeholder for the accelerator profile (Phase 4). |
| [`tpt-tachyon-profile-storage`](crates/tpt-tachyon-profile-storage/README.md) | | Placeholder for the storage profile (Phase 4). |
| [`tpt-tachyon-bench`](tools/tpt-tachyon-bench/README.md) | `tachyon-bench` | Latency, throughput and DMA benchmarks over the simulator. Pinned results in `benchmarks/results/`. |
| [`tpt-tachyon-trace`](tools/tpt-tachyon-trace/README.md) | `tachyon-trace` | Capture, filter and inspect traces. |
| [`tpt-tachyon-ctl`](tools/tpt-tachyon-ctl/README.md) | `tachyonctl` | Status, lanes, training, trace, bench. Device commands report "not available in this build". |
| [`tpt-tachyon-daemon`](tools/tpt-tachyon-daemon/README.md) | `tachyond` | Session prototype: sets up a session to a simulated device, runs a self-test workload, reports link status. |

The fuzz package [`tpt-tachyon-core-fuzz`](crates/tpt-tachyon-core/fuzz/README.md) is separate and is not part of the workspace build.

**Every number produced by this repository is a simulation result** and is tagged
`Source: sim`. There are no hardware measurements yet.

## Build and test

Requires stable Rust (MSRV 1.88, set by a dev-only dependency).

```sh
cargo build --workspace
cargo test --workspace
cargo run -p tpt-tachyon-sim -- run configs/four-lane-dock.yaml --duration 5ms
cargo run -p tpt-tachyon-bench -- dma --size 256MB --reliability R2
cargo run -p tpt-tachyon-sim -- report configs/four-lane-dock.yaml --out dashboard.html
cargo run -p tpt-tachyon-ctl -- link status
cargo run -p tpt-tachyon-daemon -- serve --duration 2s            # session, self-test, status
cargo run -p tpt-tachyon-eth-bridge --example loopback -- 200 4096   # real UDP on loopback
cargo run -p tpt-tachyon-eth-bridge --example timing --release -- 500  # host timing numbers
```

Regenerate the recorded benchmarks: `sh scripts/run-benchmarks.sh`.

No-std checks:

```sh
cargo build -p tpt-tachyon-core --no-default-features
cargo build -p tpt-tachyon-link --no-default-features
cargo build -p tpt-tachyon-transaction --no-default-features
```

Licence and SPDX checks:

```sh
cargo deny check licenses
sh scripts/check-spdx.sh
```

Fuzzing (`crates/tpt-tachyon-core/fuzz`) needs `cargo-fuzz` and is not run in CI. See its README.

## Non-goals (for early versions)

- Not general Wi-Fi, and not a replacement for it.
- Not wireless CPU RAM. Memory-extension semantics come later, with no DDR-latency claims.
- Not faster than light.

## Documents

- [`spec.txt`](spec.txt): design spec (source of truth) and [`SPEC.md`](SPEC.md) (headings added)
- [`docs/spec-decisions.md`](docs/spec-decisions.md): the §33 decisions, with IDs used in code
- [`docs/architecture.md`](docs/architecture.md), [`docs/latency-budget.md`](docs/latency-budget.md),
  [`docs/reliability-modes.md`](docs/reliability-modes.md), [`docs/lane-bonding.md`](docs/lane-bonding.md),
  [`docs/host-integration.md`](docs/host-integration.md), [`docs/trace-format.md`](docs/trace-format.md) (v1, final),
  [`docs/timing-and-transports.md`](docs/timing-and-transports.md) (measured host timing, raw Ethernet decision),
  [`docs/performance-targets.md`](docs/performance-targets.md) (T0–T4 status against measured results),
  [`docs/threat-model.md`](docs/threat-model.md) (draft, not yet reviewed), and
  [`docs/security-decisions.md`](docs/security-decisions.md) (AEAD choice, key handling)
- [`formal/`](formal/): cell schema, TLA+ models (not yet checked), invariant map
- [`todo.md`](todo.md): the project plan
- [`benchmarks/results/`](benchmarks/results/): recorded simulation results (dashboard: `dock-4lane-dashboard.html`)

## Licence

Licensed under either of

- Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE))
- MIT license ([LICENSE-MIT](LICENSE-MIT))

at your option.

### Contributions

Unless you state otherwise, any contribution you submit for inclusion is
licensed under the MIT OR Apache-2.0 dual licence above, without any additional terms or conditions.

Copyright © 2026 TPT Solutions.
