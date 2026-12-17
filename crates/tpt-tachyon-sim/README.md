# tpt-tachyon-sim

A **deterministic simulator** of the Tachyon link. It models slotted,
credit-limited transmission over bonded lanes, with propagation, skew, jitter,
bit errors, loss, retry, in-order delivery, and fault injection. Identical
configs and seeds give identical output.

Part of [tpt-tachyon](../../README.md). It drives the protocol crates
[`tpt-tachyon-core`](../tpt-tachyon-core/README.md) and
[`tpt-tachyon-link`](../tpt-tachyon-link/README.md).

> **Every number this crate produces is a simulation result.** Reports say
> `Source: sim (not a hardware measurement)`. Do not quote them as hardware
> measurements (spec §26, risk watchlist §30).

- **Status:** working. The four-lane dock (spec §23.1) runs with all nine
  workloads, plus reports, traces and an HTML dashboard.
- **Spec sections:** §23 (simulation plan), §26 (latency budget), §31 (report fields).
- **Not `no_std`:** it uses `std` for files, YAML and reports.

## What it models

- **Slotted MAC.** Each transmission starts on a slot boundary (`slot_ns` plus
  `guard_ns`) and skips obstruction windows.
- **Lanes.** Cells are striped round-robin over lanes active at the time. Each
  lane serialises one cell at a time. Failed lanes drop out, and a lane that dies
  in flight loses its cell.
- **Propagation.** `base_latency_ns` + per-lane skew + uniform jitter.
- **Errors.** Corruption with probability `1 - (1 - BER)^bits`, configurable loss, and
  BER multipliers for retry storms.
- **Flow control.** One credit per cell per virtual channel. Strict-priority
  arbitration across VCs, so VC 0 is not starved by bulk traffic.
- **Reliability.** R0 delivers corrupt cells unchecked. R1 drops them. R2, R3 and
  R4 retransmit up to `retry_limit` and then fail. R3 and R4 deliver in order.
- **FEC cost.** An optional 9/10 rate with a decode latency, from the link crate.

## Modules

| Module | Contents |
|---|---|
| `config` | `LinkConfig` (YAML `link:` section, `deny_unknown_fields`) and `validate`. Defaults match the spec §23.1 dock. |
| `engine` | `simulate(cfg, faults, messages, record_trace)`. The discrete-time core. |
| `workload` | `Workload` (nine named workloads) and `plan`, which produces messages and faults. |
| `channel` | `Faults`: obstructions, lane failures, throttling, BER multiplier. |
| `phy` | `PhyProfile` (six profiles, one implemented) and the `Phy` trait with `SimPhy`. |
| `metrics` | `Report`, `fmt_ns`, `html_dashboard`. |
| `trace` | Draft v1 text trace: `format` and `parse`. |
| `api` | `run_workload`, `run_latency`, `run_dma`, and argument parsers for sizes, durations and reliability modes. |
| `rng` | SplitMix64. Fully determined by its seed. |

## Workloads

| Name | Traffic | Default mode |
|---|---|---|
| `ai-tensor` | 256 KiB messages every 100 µs on VC 2 | R2 |
| `nvme-random-read` | 4 KiB reads every 2 µs on VC 5, with round-trip overhead | R3 |
| `gpu-command-queue` | 64 B commands every 1 µs on VC 2 | R2 |
| `video-stream` | 8 KiB frames at 30 fps on VC 3 | R1 |
| `memory-page-prefetch` | Bursts of 32 × 4 KiB pages on VC 2 | R2 |
| `link-obstruction` | Tensor traffic with two 200 µs blockages | R2 |
| `lane-failure` | Tensor traffic with the last lane dying mid-run | R2 |
| `retry-storm` | Tensor traffic with BER × 1000 | R2 |
| `thermal-throttling` | Tensor traffic with the rate halved in the second half | R2 |

## Command line

```sh
cargo run -p tpt-tachyon-sim -- run configs/four-lane-dock.yaml --duration 5ms
cargo run -p tpt-tachyon-sim -- run configs/four-lane-dock.yaml --workload retry-storm --reliability R3
cargo run -p tpt-tachyon-sim -- run configs/four-lane-dock.yaml --workload ai-tensor --trace out.trace
cargo run -p tpt-tachyon-sim -- report configs/four-lane-dock.yaml --out dashboard.html
cargo run -p tpt-tachyon-sim -- list-workloads
cargo run -p tpt-tachyon-sim -- phy-profiles
```

## Library use

```rust,ignore
use tpt_tachyon_sim::{run_workload, LinkConfig, Workload};

let text = std::fs::read_to_string("configs/four-lane-dock.yaml")?;
let cfg = LinkConfig::from_yaml(&text)?;
let (report, _trace) = run_workload(&cfg, Workload::AiTensor, None, 5_000_000, false)?;
print!("{}", report.render());
```

## Configuration

```yaml
link:
  name: desk-dock-60ghz
  lanes: 4
  lane_rate_gbps: 25
  base_latency_ns: 500
  jitter_ns: 100
  ber: 1.0e-9
  slot_ns: 256
  guard_ns: 16
  retry_window_cells: 64   # credits per VC
  cell_size: 256           # 64, 128, 256 or 512
  loss_probability: 0.0
  lane_skew_ns: [0, 5, 10, 15]
  retry_limit: 4
  seed: 1
```

Unknown keys are rejected. The complete field list is in the `config` module.

## Output

The report has these fields, in this order: workload, link, payload, lanes
(active / configured), cell size, reliability, median and P99 latency,
throughput (Gb/s), retries and retry rate, ordering violations, credit stalls,
lost, failed, corrupt-delivered and incomplete counts, and the mean per-cell
breakdown (queue, slot, serialisation, propagation, retry, reorder).

Recorded runs are in [`benchmarks/results/`](../../benchmarks/results/).

## Testing

```sh
cargo test -p tpt-tachyon-sim
```

Tests cover determinism (same seed, same outcome), retry recovery in R2 and
corruption delivery in R0, the credit window, lane-failure survival, VC isolation
(control latency stays under 2 µs next to a 1 MiB bulk transfer), config
validation, the trace round trip, and PHY parameter mapping.

## Limitations

- **Clock drift is a receiver error only.** `clock_drift_ppm` (default 0, limited to
  ±1000) scales each arrival timestamp. The master clock and sync cells are not simulated.
- **No PHY or MAC processing delay.** Those latency components are always zero.
  They are not measurements.
- **Slot model simplification.** A lane carries one cell per slot, which caps a
  lane below its raw rate. The dock's 25.4 Gb/s ceiling follows from this.
- **Only the `sim` PHY is implemented.** The other profiles are named in
  `phy::PhyProfile` but cannot run.

## Related crates

- [`tpt-tachyon-link`](../tpt-tachyon-link/README.md) and [`tpt-tachyon-core`](../tpt-tachyon-core/README.md): the models being simulated
- [`tpt-tachyon-bench`](../../tools/tpt-tachyon-bench/README.md), [`tpt-tachyon-trace`](../../tools/tpt-tachyon-trace/README.md), [`tpt-tachyon-ctl`](../../tools/tpt-tachyon-ctl/README.md): tools built on this crate

## Licence

MIT OR Apache-2.0. See the [workspace README](../../README.md#licence).
