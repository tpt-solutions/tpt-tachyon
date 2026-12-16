# tpt-tachyon-ctl

Control utility (`tachyonctl`) for a Tachyon link. It reports link status and
lanes, runs training, captures traces, and runs benchmarks.

Part of [tpt-tachyon](../../README.md). Depends on
[`tpt-tachyon-sim`](../../crates/tpt-tachyon-sim/README.md) and
[`tpt-tachyon-link`](../../crates/tpt-tachyon-link/README.md).

- **Status:** `link`, `train`, `trace` and `bench` run against the simulator.
  `discover`, `pair` and `profile attach` are not implemented. They print a message and exit with code 3.

## Run

```sh
cargo run -p tpt-tachyon-ctl -- link status
```

The binary is named `tachyonctl`.

## Commands

| Command | Status | Purpose |
|---|---|---|
| `link status [--config FILE]` | Simulated | Link state machine state |
| `link lanes [--config FILE]` | Simulated | Per-lane health |
| `train [--mode directional]` | Simulated | Run training and report the agreed contract |
| `trace --vc N [--show-retries] [--workload NAME] [--duration DUR] [--reliability R] [--out FILE] [--config FILE]` | Simulated | Show a VC's events, or write them to a file |
| `bench latency\|throughput ...` | Simulated | Same as `tachyon-bench`, with the same options |
| `discover` | Not implemented (exit 3) | Find devices |
| `pair` | Not implemented (exit 3) | Pair with a device |
| `profile attach` | Not implemented (exit 3) | Attach a device profile (spec §20) |

Exit code 3 means "not implemented in this build". Scripts can rely on it.

## Examples

```sh
tachyonctl link status
tachyonctl link lanes --config configs/four-lane-dock.yaml
tachyonctl train --mode directional
tachyonctl trace --vc 2 --show-retries --workload retry-storm
tachyonctl bench latency --payload 256B
```

## Limits

- Everything runs in the simulator. Nothing talks to a real device.
- The discovery, pairing and profile commands wait for the Phase 1 and Phase 4 work.

## Licence

MIT OR Apache-2.0. See the [workspace README](../../README.md#licence).
