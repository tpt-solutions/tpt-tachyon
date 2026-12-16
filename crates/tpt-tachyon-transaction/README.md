# tpt-tachyon-transaction

The **transaction layer** of the Tachyon interconnect. It tracks non-posted
operations until they complete or time out, and gives the body formats for
reads, writes, DMA descriptors, fences, streams, doorbells and interrupts.

Part of [tpt-tachyon](../../README.md). Depends on
[`tpt-tachyon-core`](../tpt-tachyon-core/README.md) and
[`tpt-tachyon-link`](../tpt-tachyon-link/README.md).

- **Status:** implemented and unit-tested. No transport calls it yet beyond the
  Phase 1 simulator and UDP bridge work in progress.
- **`no_std`:** yes, with fixed-capacity tables and no allocation.
- **Spec sections:** §9.3 (transaction layer), §13 (opcodes), §17 (ordering),
  §20.2 (DMA profile).

## What it provides

| Module | Contents |
|---|---|
| root | `PendingTable<N>`: the bounded table of non-posted transactions. `expire` turns missed deadlines into error completions, so a transaction never vanishes silently. `Completion`, `TxnKind`, `TxnError`. |
| `read` | READ_REQ body (`u32` length), parsing that rejects zero length, and a `ReadTracker` alias. |
| `write` | Posted-write flag, non-posted write tracking through WRITE_CPL. |
| `dma` | `DmaDescriptor` (22-byte body, validated VC and reserved byte), `chunks` iterator that yields cell-sized pieces with a `last` marker, `cell_count`. |
| `fence` | FENCE body (`u16` VC mask) and its mapping onto the link's `Kind::Fence`. |
| `stream` | `StreamReceiver` for loss-tolerant modes. It counts gaps (lost cells), out-of-order arrivals and duplicates. |
| `signal` | `Doorbell` (6-byte body) and the INTERRUPT vector body. |

## Usage

```rust,ignore
use tpt_tachyon_transaction::dma::DmaDescriptor;
use tpt_tachyon_transaction::read::{self, ReadTracker};

// Split a 1000-byte transfer into cells of at most 256 payload bytes.
let d = DmaDescriptor { src: 0x1000, dst: 0x2000, len: 1000, vc: 2 };
let chunks: Vec<_> = d.chunks(256).collect();
assert_eq!(chunks.len(), 4);
assert!(chunks[3].last);

// Track a read and time it out if the completion never arrives.
let mut reads: ReadTracker<8> = ReadTracker::new();
read::issue(&mut reads, /* id */ 7, /* now ns */ 0, /* timeout ns */ 200)?;
```

## Behaviour

- **Timeouts are errors.** `PendingTable::expire` writes `Completion::Error`
  with `WireCode::Timeout` for each expired entry. Leftover entries are reported on the next call if the output slice is full.
- **Posted writes are never tracked.** Only non-posted reads and writes occupy
  the table. Ordering against later reads comes from fences in the link layer.
- **Malformed bodies are rejected.** Zero-length reads and DMA, bad VCs,
  non-zero reserved bytes and empty fence masks all return `TxnError::Malformed`.

## Testing

```sh
cargo test -p tpt-tachyon-transaction
cargo build -p tpt-tachyon-transaction --no-default-features
```

## Limitations

- DMA descriptors carry a 32-bit length, so one descriptor is at most 4 GiB.
- Scatter-gather lists are not defined.
- Atomic and prefetch operations are reserved opcodes and have no code here.

## Related crates

- [`tpt-tachyon-core`](../tpt-tachyon-core/README.md)
- [`tpt-tachyon-link`](../tpt-tachyon-link/README.md)
- [`tpt-tachyon-sim`](../tpt-tachyon-sim/README.md)

## Licence

MIT OR Apache-2.0. See the [workspace README](../../README.md#licence).
