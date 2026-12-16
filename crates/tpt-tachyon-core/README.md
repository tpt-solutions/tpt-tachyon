# tpt-tachyon-core

The wire model of the Tachyon interconnect: the fixed-size **cell** format, the
opcode table, wire error codes, the protocol version rules, and the
**fast-path session contract** that two peers negotiate before deterministic
mode starts.

Part of [tpt-tachyon](../../README.md), a deterministic, short-range,
high-bandwidth wireless interconnect. This crate is the bottom of the stack and
has no dependencies on the rest of it.

- **Status:** Draft v0.1 (spec §12, §13, §22.3). Implemented and tested. Not yet
  used on real hardware.
- **`no_std`:** yes. No heap allocation and no `unsafe` code. The `std` feature
  is on by default. The `alloc` feature is declared for downstream use but
  adds nothing yet.
- **Source of truth:** [`spec.txt`](../../spec.txt). Decisions that refine it are
  listed in [`docs/spec-decisions.md`](../../docs/spec-decisions.md) as D-01 to D-13.

## What it provides

| Module | Contents |
|---|---|
| `cell` | 40-byte header (D-01), `encode`/`decode` for cells of 64, 128, 256 or 512 bytes, optional payload CRC trailer, `flags`, `CellSize`, `MAX_VC` |
| `crc` | CRC-32/IEEE, a `const fn` (D-03). Check value for `"123456789"` is `0xCBF43926` |
| `opcode` | The v0 opcodes (`Opcode`), their cell types (`CellType`), the reserved later opcodes, and the bitmask helper `all_mask` |
| `error` | `Error` for parse and validation failures, `WireCode` for `ERROR` cell payloads |
| `session` | `FastPathContract`, `ContractError`, `negotiate`, `to_wire`/`from_wire` (33-byte form, D-13), `Profile`, `SecurityMode`, `ReliabilityMode`, `ClockMode`, `DEFAULT_VC_RELIABILITY`, `payload_crc_required` (D-12) |
| `version` | `ProtocolVersion` with one-byte wire form and negotiation rules (D-02) |

## Usage

```rust
use tpt_tachyon_core::cell::{self, CellSize, Header};
use tpt_tachyon_core::opcode::Opcode;

// Encode a PING with no payload into a 64-byte cell.
let header = Header::new(Opcode::Ping, /* vc */ 0, /* sequence */ 1, /* payload_len */ 0);
let mut buf = [0u8; 64];
let n = cell::encode(&header, &[], CellSize::B64, &mut buf)?;
assert_eq!(n, 64);

// Decoding validates everything: size, header CRC, reserved bytes, version,
// opcode and cell type, VC, flags, padding and payload CRC.
let (decoded, payload) = cell::decode(&buf)?;
assert_eq!(decoded, header);
assert!(payload.is_empty());
# Ok::<(), tpt_tachyon_core::Error>(())
```

Session negotiation:

```rust,ignore
use tpt_tachyon_core::session::FastPathContract;

// `host` and `device` are each side's proposal (see the session module).
let agreed = FastPathContract::negotiate(&host, &device)?;
// Largest common cell size, minimum lane count and retry limit, and the
// opcodes both sides enable.
```

## Guarantees

- **Decoding never panics.** Property tests feed random bytes and random
  single-bit flips (`tests/properties.rs`). A cargo-fuzz target asserts that every accepted cell re-encodes
  byte for byte (`fuzz/`).
- **Layout is pinned.** `formal/cell_schema/cell_header.txt` is the single
  source for field offsets. `tests/formal_schema.rs` checks the encoder against it.
  A golden vector was computed independently with Python's `zlib.crc32`.
- **Reserved bits are rejected.** Flags 4–31, header byte 11 and any unknown
  opcode or cell type are errors, not ignored.

## Features

| Feature | Default | Effect |
|---|---|---|
| `std` | yes | Enables std-only code paths. The crate builds with `--no-default-features`. |
| `alloc` | no | Declared for future use. Nothing depends on it yet. |

## Testing

```sh
cargo test -p tpt-tachyon-core
cargo build -p tpt-tachyon-core --no-default-features
```

## Non-goals

- Transport, timing and scheduling. Those are in
  [`tpt-tachyon-link`](../tpt-tachyon-link/README.md).
- Transaction semantics such as tracking reads and DMA.
  See [`tpt-tachyon-transaction`](../tpt-tachyon-transaction/README.md).
- Cryptography. The header carries a `key_epoch` byte and reserved bits for
  future security modes, but no primitive is implemented here.

## Related crates

- [`tpt-tachyon-link`](../tpt-tachyon-link/README.md): link layer built on this format
- [`tpt-tachyon-transaction`](../tpt-tachyon-transaction/README.md): transaction layer
- [`tpt-tachyon-eth-bridge`](../tpt-tachyon-eth-bridge/README.md): cells over UDP

## Licence

MIT OR Apache-2.0. See the [workspace README](../../README.md#licence).
