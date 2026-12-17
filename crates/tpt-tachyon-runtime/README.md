# tpt-tachyon-runtime

The **userspace runtime** for Tachyon (Phase 1). It gives an application remote
buffers, a stream channel, DMA, doorbells and interrupts. The traffic runs over
the [eth-bridge](../tpt-tachyon-eth-bridge/README.md). The remote end is a
**simulated device**, a software endpoint on a background thread.

Part of [tpt-tachyon](../../README.md).

- **Status:** working over loopback, with tests. The device is software, not hardware.
- **Not `no_std`:** it uses threads and sockets through the bridge.

## What the host can do

| Call | What it does |
|---|---|
| `alloc(len)` | Allocates a remote buffer on the device. |
| `free(buf)` | Frees it. |
| `write(buf, offset, data)` | Writes bytes into the buffer. Returns after the device confirms. |
| `read(buf, offset, len)` | Reads bytes back. |
| `dma(src, src_off, dst, dst_off, len)` | Copies between two buffers with the device's DMA engine. Returns the bytes moved. The device then sends an interrupt for the request. |
| `doorbell()` | Rings the doorbell and waits for the acknowledgement. |
| `stream_send(data)` | Sends bytes on the stream channel. Streams are in order and have no reply. |
| `interrupts_seen()` | Interrupts received so far. |

Every call is a request and a reply, matched by tag. Other messages that arrive
while a call waits are queued, so calls can be made in any order.

## Usage

```rust,ignore
use tpt_tachyon_core::session::Profile;
use tpt_tachyon_runtime::attach_simulated_device;

let (mut host, device) = attach_simulated_device(4, Profile::Dma, None)?;
let buf = host.alloc(4096)?;
host.write(&buf, 0, b"hello")?;
assert_eq!(host.read(&buf, 0, 5)?, b"hello");
let stats = device.stop()?;      // stops the device thread and returns its counters
```

`attach_simulated_device(lanes, profile, key)`:

- `profile`: `Profile::Dma` for buffers and DMA, `Profile::Stream` for the stream channel.
- `key`: `Some(key)` turns on `auth` mode on both ends with the same 16-byte key.

Dropping the `DeviceHandle` also stops the device.

## Wire format

Messages are carried as bridge messages. The header is 18 bytes: operation,
status, tag, buffer id, offset. Then comes the body. Full layout and the
operation list are in `src/wire.rs`. Control traffic uses VC 0, data uses VC 2,
and streams use VC 3.

## Simulated device limits

- Up to 64 buffers, each up to 16 MiB, and 64 MiB in total.
- Out-of-range access is refused with status `OUT_OF_RANGE`, and the device
  checks it again even though the host checks it first.
- Requests for a missing buffer return `NO_BUFFER`.

## Limitations

- **No retransmission.** The bridge does not retransmit (D-14), so a lost cell is lost.
- **Opcodes are not mapped to cell opcodes.** Messages ride inside STREAM cells.
  Mapping them to READ_REQ, WRITE and DMA_DESC cells is later work.
- **The pending queue is unbounded** while a call waits for its reply.
- **Auth is the placeholder tag** from `tpt-tachyon-link` (decision D-11).
- **Timing is host-OS timing**, see [`docs/timing-and-transports.md`](../../docs/timing-and-transports.md).

## Testing

```sh
cargo test -p tpt-tachyon-runtime
```

Covers: round trip of 20 KB across 4 lanes; out-of-range access refused before
sending; free then reuse refused; DMA copy and interrupt; in-order stream;
doorbells; auth mode end to end; stream profile session; and handle drop.

## Related crates

- [`tpt-tachyon-eth-bridge`](../tpt-tachyon-eth-bridge/README.md): the transport
- [`tpt-tachyon-core`](../tpt-tachyon-core/README.md): contract and profiles
- [`tpt-tachyon-daemon`](../../tools/tpt-tachyon-daemon/README.md): `tachyond`, which runs a session with this runtime

## Licence

MIT OR Apache-2.0. See the [workspace README](../../README.md#licence).
