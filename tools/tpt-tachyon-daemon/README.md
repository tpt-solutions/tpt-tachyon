# tpt-tachyon-daemon

`tachyond`: the Tachyon session daemon, as a Phase 1 prototype. It sets up a
session to a simulated device on loopback, runs a self-test workload on each
tick, prints link and telemetry status, and exits.

Part of [tpt-tachyon](../../README.md). Built on
[`tpt-tachyon-runtime`](../../crates/tpt-tachyon-runtime/README.md).

- **Status:** `serve` works. It is not yet a long-running service.

## Run

```sh
cargo run -p tpt-tachyon-daemon -- serve --duration 5s --tick 500ms
cargo run -p tpt-tachyon-daemon -- serve --lanes 2 --profile stream
cargo run -p tpt-tachyon-daemon -- serve --key tachyon-demo-key   # exactly 16 bytes; auth mode
```

## Options for `serve`

| Option | Default | Meaning |
|---|---|---|
| `--lanes N` | 4 | Lanes, 1..=8 |
| `--duration DUR` | 2s | How long to run. Units: `us`, `ms`, `s` |
| `--tick DUR` | 500ms | Self-test and status interval |
| `--profile dma\|stream` | dma | Session profile |
| `--key KEY16` | none | Enables `auth` mode. The tag is a placeholder, not cryptographic. |

## What a run does

1. Sets up the session (handshake on every lane).
2. Each tick: allocates two remote buffers, writes a pattern, reads it back,
   runs a DMA copy, reads the copy back, and frees both buffers. Each step
   checks the device's answer.
3. Prints one status line per tick: link state, cells sent, rejected cells,
   corrupt rate, authentication failures, replays, and interrupts.
4. Stops the device and prints the device counters.

The exit code is 0 when every self-test passed, 1 when any failed or none ran,
and 2 for usage errors.

Sample output (four lanes, two seconds):

```
session up: 4 lanes, profile Dma, security plain
[  0.01s] link Up | sent 37 | rejected 0 | corrupt 0 ppm | auth failures 0 | replays 0 | interrupts 1
...
done: 4 self-tests passed, 0 failed; device handled 32 requests (0 errors), wrote 4096 B, read 8192 B, DMA 4096 B, 4 interrupts
```

## Not yet

- A daemon that stays up and accepts client connections.
- A scheduler loop driven by the superframe plan in `tpt-tachyon-link`.
- Link-controller actions: lane degradation is computed in `tpt-tachyon-link`
  but not acted on here.
- Hardware. All sessions are on loopback to a software device.

## Licence

MIT OR Apache-2.0. See the [workspace README](../../README.md#licence).
