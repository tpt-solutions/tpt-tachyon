<!-- SPDX-License-Identifier: MIT OR Apache-2.0 -->
# Performance targets and measured status

The targets are the staged table in `spec.txt` §6 ("staged targets, not promises").
This page records where each stage stands against measured results. Update it
whenever a benchmark or a measurement in `benchmarks/results/` or `docs/timing-and-transports.md` changes.

Every number below is labelled with its source. None is a hardware measurement
unless the row says so.

| Stage | Medium | Target latency | Target throughput | Status | Source of numbers |
|---|---|---|---|---|---|
| **T0** | Simulator | Configurable | Configurable | **Working.** Dock model: 784 ns median and 937 ns P99 for one 256-byte cell; 25.41 Gb/s DMA of 256 MiB on 4 lanes (R2). | `benchmarks/results/latency-256B-R2.txt`, `dma-256MB-R2.txt`. `Source: sim`. |
| **T1** | Existing 60 GHz / Ethernet-like prototype | 20–250 µs | 1–20 Gbps | **Not met.** eth-bridge on loopback: 2.2 ms median one-cell round trip; about 2.0 MB/s (≈ 0.016 Gb/s) sustained. Hardware does not exist yet. | `docs/timing-and-transports.md` (host timing, run on 2026-12-17). Loopback throughput from `cargo run --release -p tpt-tachyon-eth-bridge --example loopback -- 200 4096`. Not a radio measurement. |
| **T2** | FPGA + custom MAC | 2–20 µs | 10–100 Gbps | **Not started.** Link layer is Rust only. No FPGA board (see procurement in `todo.md`). | None. |
| **T3** | Custom PHY / sub-THz / optical | 0.5–5 µs | 100 Gbps+ | **Not started.** Research only (Phase 5). | None. |
| **T4** | On-package / near-field | 10–500 ns | Variable | **Not started.** Chiplet-scale research only. | None. |

## Reading the table

- T0 meets its goal by definition: it is a model. Its numbers are only as good as its assumptions. The
  model's limitations are in `crates/tpt-tachyon-sim/README.md`.
- T1 is a prototype on a general-purpose OS. Its misses come from the host
  scheduler and the UDP path, not from the protocol. Closing the gap needs a
  real-time path or hardware. The eth-bridge cannot reach the 20 µs floor on
  this OS (`docs/timing-and-transports.md`).
- The simulator's 25 Gb/s is a slot-model ceiling. It is not a link-rate claim.

## Changes to make the table true

- T1 latency and throughput need a transport with a bounded wake-up time. The
  candidates are the raw-Ethernet path (not started) or a real-time host.
- T2 and above need hardware. Those rows stay "not started" until hardware exists.
