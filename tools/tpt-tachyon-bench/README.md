# tpt-tachyon-bench

Command-line benchmark driver (`tachyon-bench`) for the simulated Tachyon link.
It runs the latency, throughput and DMA scenarios from spec §23 and prints the
simulator's report.

Part of [tpt-tachyon](../../README.md). Built on
[`tpt-tachyon-sim`](../../crates/tpt-tachyon-sim/README.md).

> Results are **simulation results**, not hardware measurements.

## Run

```sh
cargo run -p tpt-tachyon-bench -- latency --payload 256MB --duration 5ms
```

The binary is named `tachyon-bench`. After `cargo install --path tools/tpt-tachyon-bench`
you can run it directly. The subcommand must come first; options follow it.

## Subcommands

| Command | Options | Defaults | Scenario |
|---|---|---|---|
| `latency` | `--payload SIZE`, `--duration DUR` | 256 B, 1 ms | Per-cell latency for one payload size |
| `throughput` | `--duration DUR` | 10 ms | Sustained AI-tensor traffic (the `ai-tensor` workload) |
| `dma` | `--size SIZE` (required) | R2 | Bulk transfer of the given size |

Global options, given with any subcommand:

- `--config FILE`: a link YAML file. Without it, the built-in spec §23.1 dock
  (`configs/four-lane-dock.yaml`, compiled in) is used.
- `--reliability R0|R1|R2|R3|R4`: the reliability mode. The default is R2.

Units: sizes accept `KB`, `MB` and `GB`, and durations accept `ns`, `us` and `ms`.

## Examples

```sh
tachyon-bench latency --payload 256B --duration 1ms
tachyon-bench throughput --duration 5ms --reliability R3
tachyon-bench dma --size 256MB --reliability R2
tachyon-bench dma --size 16MB --config configs/four-lane-dock.yaml --reliability R0
```

## Reproducing the recorded results

```sh
sh scripts/run-benchmarks.sh
```

The script regenerates everything under
[`benchmarks/results/`](../../benchmarks/results/). The output is deterministic:
the same seed and config give the same numbers.

## Limits

- Only the simulator backend exists.
- `throughput` always uses the AI-tensor workload. For other workloads, use
  `tachyon-sim run --workload NAME`.
- The results inherit the model's assumptions: slot timing, zero PHY and MAC
  delay, and no clock drift. See the simulator's limitations.

## Licence

MIT OR Apache-2.0. See the [workspace README](../../README.md#licence).
