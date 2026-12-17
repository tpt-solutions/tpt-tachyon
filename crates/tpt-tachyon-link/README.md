# tpt-tachyon-link

The deterministic **link layer** of the Tachyon interconnect. It covers
per-channel credit flow control, slot-based superframe scheduling, lane
striping and health, a bounded reorder buffer, a retry window, ordering fences,
clock drift estimation, the link-state machine, a placeholder control-plane
MAC, and an FEC cost model.

Part of [tpt-tachyon](../../README.md). Depends on
[`tpt-tachyon-core`](../tpt-tachyon-core/README.md).

- **Status:** implemented and unit-tested. The authentication and FEC parts are
  placeholders, as noted below.
- **`no_std`:** yes. Every structure has a fixed, const-generic capacity, so the
  logic can be ported to FPGA fabric in Phase 2 (spec §29).
- **Spec sections:** §11 (lanes), §14 (reliability), §15 (MAC), §16 (flow
  control), §17 (ordering), §21.2 (control-plane auth), §9.2 (link layer).

## Modules

| Module | What it does | Decision |
|---|---|---|
| `credit` | `CreditTable`: per-VC credits. Consuming with none available fails and changes nothing. Returns never exceed the limit. `CREDIT` cell body codec. | §16 |
| `scheduler` | `Schedule`: an ordered superframe of `Slot`s (sync, control, downlink, uplink, retry, train, telemetry). One owner per slot, so no contention. Slot starts and guard bands are computed exactly. | §15 |
| `lane` | `LaneMask`, `stripe_lane` (round-robin over active lanes), `LaneStats` (latency, jitter, error ppm, reorder distance), `LaneManager` (degrades at most one lane per evaluation, never the last), `ReorderBuffer` (bounded, in-order, duplicate-suppressing). | D-07, D-08 |
| `retry` | `RetryTracker`: fixed window, retransmit interval, attempt budget, hard deadline. Yields `Retransmit` or `Fail` with a `WireCode`. | D-09 |
| `ordering` | `OrderTracker`: per-VC order, fences over a VC mask. A fence never passes earlier work on its mask, and later traffic cannot pass it. | §17 |
| `clock` | `DriftEstimator` (drift in ppm from sync samples); `SlaveClock` (maps local time to master time with drift correction; ignores duplicate or reordered SYNC cells); SYNC body codec (`encode_sync_body`, `decode_sync_body`, 12 bytes). Not yet exchanged over a transport. | §15.3 |
| `telemetry` | `Telemetry`: counters for sent, lost, corrupt and retransmitted cells, latency min/mean/max, smoothed jitter, lane skew, and a BER estimate from corrupt cells. Thermal and beam quality are stored only when a PHY reports them. `snapshot()` gives the derived rates in ppm. | Phase 1 telemetry |
| `training` | `step`: the link state machine (Down, Discover, Training, Up, Degraded). RESET goes to Down from any state. Undefined transitions are errors. | D-10 |
| `auth` | **Placeholder, not cryptographic.** `placeholder_tag` (a keyed FNV plus SplitMix finaliser) and `ReplayWindow` (64-entry sliding window). | D-11 |
| `fec` | `FecModel`: a cost model for a 9/10 code. It adds bytes and decode latency but implements no codec. | §9.2 |
| `crc` | Re-export and check helper for `tpt-tachyon-core`'s CRC-32. | D-03 |

## Usage

```rust,ignore
use tpt_tachyon_link::credit::CreditTable;
use tpt_tachyon_link::lane::{stripe_lane, LaneMask, ReorderBuffer};

// A sender may only transmit with a credit in hand.
let mut credits = CreditTable::uniform(64);
credits.try_consume(/* vc */ 2, 1)?;     // Err(Insufficient) when empty

// Cells are striped over the active lanes by sequence number.
let lanes = LaneMask::all(4).without(2); // lane 2 degraded
assert_eq!(stripe_lane(3, lanes), Some(3));

// The receiver delivers in sequence and drops duplicates.
let mut rb: ReorderBuffer<64, u8> = ReorderBuffer::new(0);
rb.insert(1, 1)?;
rb.insert(0, 0)?;
assert_eq!(rb.pop_ready(), Some((0, 0)));
assert_eq!(rb.pop_ready(), Some((1, 1)));
```

## Invariants (mirrored from `formal/invariants`)

- No data cell is sent without a credit (`credit::tests`).
- A reliable channel delivers in order, or reports failure, and a retried cell is delivered at most once (`ReorderBuffer` and `properties.rs`).
- A fenced transaction cannot pass earlier incomplete work (`ordering::tests`).
- The last active lane is never removed, so control traffic always has a path (`lane::tests`).

The TLA+ models that these mirror are written but not yet model-checked. See
[`formal/state_machine/README.md`](../../formal/state_machine/README.md).

## Testing

```sh
cargo test -p tpt-tachyon-link
cargo build -p tpt-tachyon-link --no-default-features
```

Property tests use `proptest` (dev-dependency): random arrival permutations
with duplicates, and random credit operations.

## Limitations

- Control-cell duplication (R4) is modelled as "send on every active lane"
  (`LaneManager::control_lanes`). The simulator does not yet send duplicates.
- The clock model has a slave clock and a SYNC codec, but no master-side
  generator and no exchange over a transport. The eth-bridge does not send SYNC cells.
- `telemetry` only knows what its caller records. The eth-bridge records sent and
  corrupt cells. It has no per-cell timestamps, so latency, jitter and lane skew stay empty there.
- Property tests in `tests/invariants.rs` check the invariants on random
  inputs. They do not prove them. TLC has not been run on the TLA+ models.
- `auth` is not a MAC. Do not use it to protect anything.
- `fec` is a cost model only.

## Related crates

- [`tpt-tachyon-core`](../tpt-tachyon-core/README.md): the cell format and session contract
- [`tpt-tachyon-transaction`](../tpt-tachyon-transaction/README.md): consumes this layer
- [`tpt-tachyon-sim`](../tpt-tachyon-sim/README.md): simulates it end to end

## Licence

MIT OR Apache-2.0. See the [workspace README](../../README.md#licence).
