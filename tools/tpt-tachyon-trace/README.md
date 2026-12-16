# tpt-tachyon-trace

Command-line tool (`tachyon-trace`) for Tachyon cell traces. It captures a trace
from a simulator run, summarises it, and filters it.

Part of [tpt-tachyon](../../README.md). Built on
[`tpt-tachyon-sim`](../../crates/tpt-tachyon-sim/README.md), whose `trace` module
reads and writes the text format.

## Run

```sh
cargo run -p tpt-tachyon-trace -- capture --workload retry-storm --out retry.trace
```

## Subcommands

| Command | Required | Optional | Purpose |
|---|---|---|---|
| `capture` | `--workload NAME`, `--out FILE` | `--duration DUR` (default 1 ms), `--config FILE` | Run a workload and write its trace |
| `inspect` | `FILE` | | Print the record count, time span and count per event kind |
| `filter` | `FILE` | `--vc N`, `--event KIND` | Print the matching records |

Event kinds for `--event`: `TX`, `RX`, `LOST`, `CORRUPT`, `RETRY`, `FAIL`,
`DELIVER`.

## Examples

```sh
tachyon-trace capture --workload retry-storm --duration 200us --out retry.trace
tachyon-trace inspect retry.trace
tachyon-trace filter retry.trace --vc 0 --event RETRY
```

The recorded trace in
[`benchmarks/results/retry-storm-R2-200us.trace`](../../benchmarks/results/retry-storm-R2-200us.trace)
was made with `capture` at a 200 µs duration.

## Format

The format is the draft v1 text trace in `tpt-tachyon-sim`. The same module
writes and parses it, so the two cannot drift apart. See also
[`docs/trace-format.md`](../../docs/trace-format.md).

## Limits

- Format version 1 is a draft. The final trace specification is an open item in
  the todo list.
- Traces come from the simulator only. There is no hardware capture.

## Licence

MIT OR Apache-2.0. See the [workspace README](../../README.md#licence).
