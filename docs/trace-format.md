<!-- SPDX-License-Identifier: MIT OR Apache-2.0 -->
# Trace format, version 1

Status: **final for v1**. The reader in `tpt-tachyon-sim` (`trace::parse`) enforces
this document. The writer (`trace::format`) emits it. Format version 2 (binary
or a more compact encoding) is not yet specified. It will be a new version
number, and v1 files will stay readable.

A trace records what happened to each cell on the link: when it was sent,
which lane carried it, and whether it arrived, was corrupt, was retried,
failed, or was delivered.

## Encoding

- Plain text, UTF-8, LF line endings (a CR before an LF is tolerated).
- Fields are separated by ASCII spaces or tabs. Leading and trailing whitespace is ignored.
- Blank lines are ignored.

## Header

The first non-blank line must be exactly:

```
# TACHYON-TRACE v1 source=sim
```

- `v1` is the format version. Any other version is rejected.
- `source=sim` marks a trace from the simulator. This is the only source value
  defined in v1. Traces from the eth-bridge or hardware will need their own
  source values in a later version of this document. A v1 reader rejects any
  other source.

A file with no header, or with a header after the first non-blank line, is rejected.

## Records

After the header, each record is one line of six fields:

```
<t_ns> <lane> <vc> <seq> <attempt> <EVENT>
```

| Field | Type | Range | Meaning |
|---|---|---|---|
| `t_ns` | unsigned integer | 0..2^64-1 | Simulated time in nanoseconds |
| `lane` | unsigned integer | 0..=7 | Lane that carried the cell |
| `vc` | unsigned integer | 0..=15 | Virtual channel |
| `seq` | unsigned integer | 0..2^32-1 | Per-VC sequence number |
| `attempt` | unsigned integer | 0..=255 | Transmission attempt; 0 is the original |
| `EVENT` | keyword | see below | What happened |

Records are written in the order the simulator produced them. That is not
necessarily sorted by `t_ns`, because an arrival is recorded at the time it
occurs but a later transmission can be recorded earlier. Readers must not
assume a sort order.

### Events

| Keyword | Meaning |
|---|---|
| `TX` | Cell transmitted on the lane |
| `RX` | Cell arrived at the receiver |
| `LOST` | Cell lost in the channel or on a failed lane |
| `CORRUPT` | Cell arrived with a bit error (failed its CRC) |
| `RETRY` | Cell scheduled for retransmission |
| `FAIL` | Cell abandoned after its retry budget or deadline |
| `DELIVER` | Cell handed to the transaction layer |

## Comments

Lines whose first non-blank character is `#` after the header are comments and are ignored.

## Errors

A reader reports the 1-based line number of the first bad line and stops. It
rejects: a missing or wrong header; a record that does not have six fields; a
non-numeric field; a lane above 7; a VC above 15; an unknown event keyword.

## Example

```
# TACHYON-TRACE v1 source=sim
# captured by tachyon-trace capture --workload retry-storm
544 0 2 0 0 TX
1141 0 2 0 0 RX
1141 0 2 0 0 DELIVER
544 1 2 1 0 TX
1206 1 2 1 0 RX
```

## Producers and consumers

- Written by `tachyon-trace capture`, `tachyon-sim run --trace FILE`, and
  `tachyonctl trace --out FILE`.
- Read by `tachyon-trace inspect` and `tachyon-trace filter`.
- Parsed by `tpt_tachyon_sim::trace::parse`.

The recorded example in [`benchmarks/results/retry-storm-R2-200us.trace`](../benchmarks/results/retry-storm-R2-200us.trace)
is a v1 trace.
