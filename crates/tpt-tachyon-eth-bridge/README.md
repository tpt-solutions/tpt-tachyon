# tpt-tachyon-eth-bridge

The **eth-bridge PHY**: Tachyon cells carried over real UDP sockets, one socket
per lane. It is the first Phase 1 transport. It provides the session
handshake, lane striping, credit flow control and per-channel reordering on a
real network stack.

Part of [tpt-tachyon](../../README.md). Depends on
[`tpt-tachyon-core`](../tpt-tachyon-core/README.md) and
[`tpt-tachyon-link`](../tpt-tachyon-link/README.md).

- **Status:** working on loopback, with tests and an example. Retransmission
  is not implemented (open decision D-14).
- **Platforms:** Windows and Linux, using `std::net::UdpSocket`.
- **Not `no_std`:** it needs sockets.

## How it works

1. **Bind.** `Bridge::bind_loopback(lanes, contract)` opens one non-blocking UDP
   socket per lane on `127.0.0.1` with an OS-chosen port.
2. **Connect.** Each side passes the peer's lane addresses to `connect`. Lane *i* talks to peer lane *i*.
3. **Handshake.** Each side sends a PING on a 256-byte bootstrap cell. The body
   is its 33-byte `FastPathContract` (D-13). Each side negotiates the agreed
   contract (D-06). It keeps sending until it has the peer's contract, then
   stops. It answers any PING it receives until negotiation is done.
4. **Send.** A message is split into cells of the agreed size. Each cell waits for a credit on its VC. The cell goes out on the lane given by round-robin striping (D-07).
5. **Receive.** `poll` drains every lane socket without blocking. Data cells
   go through a per-VC `ReorderBuffer` (64 cells), so duplicates are dropped and
   order is restored. A message is delivered when its `LAST_IN_TXN` cell arrives.
   Each delivered cell returns one credit with a CREDIT cell.

## Usage

```rust,ignore
use std::time::Duration;
use tpt_tachyon_eth_bridge::Bridge;

let mut host = Bridge::bind_loopback(4, host_contract)?;
let mut device = Bridge::bind_loopback(4, device_contract)?;
host.connect(device.local_addrs()?)?;
device.connect(host.local_addrs()?)?;

// Each side runs its handshake (in its own thread or task).
let agreed = host.handshake(Duration::from_secs(5))?;

host.send(/* vc */ 2, &payload)?;
let (vc, message) = device.recv_timeout(Duration::from_secs(10))?;
```

Run the example, which uses two bridges on loopback and reports throughput:

```sh
cargo run -p tpt-tachyon-eth-bridge --example loopback -- 200 4096
```

## Guarantees and behaviour

- **Order within a VC.** Messages on one VC arrive in order. Messages on
  different VCs may interleave, because they travel on different lanes.
- **Bounded memory.** Each VC has a fixed reorder window of 64 cells. The
  negotiated reorder window must not exceed this.
- **Windows-safe.** Windows reports a send to a closed port as `ConnectionReset`
  on the next receive. The bridge treats that as "no datagram" in both directions.
- **Malformed datagrams are counted and dropped,** not returned as errors.

## Limits (current)

- **No retransmission.** A lost cell is lost. Retransmission needs an
  acknowledgement opcode, which the spec does not define yet (D-14).
- **Throughput is modest.** On loopback the example sends 0.8 MB in about
  0.44 s. Polling uses 200 µs sleeps, and each delivered cell returns its own
  CREDIT cell. Both are simple and both are targets for later work.
- **Auth is a placeholder.** With a key, data, CREDIT and RESET cells carry the
  placeholder tag from `tpt-tachyon-link::auth`. That tag is not cryptographic
  (D-11). The handshake PING is plain, and encrypted or isolated modes are not implemented.
- **No time sync.** Slot timing is not enforced over UDP. Measured jitter is in
  [`docs/timing-and-transports.md`](../../docs/timing-and-transports.md).
- **Loopback tested only.** Multi-host runs and non-loopback addresses are untested.
- **Pending messages are unbounded** on the receive side until the caller calls `recv`.

## Reset, close and reconnect

- `reset()` sends a RESET cell, clears the session, and moves the link to `Down`.
  The session generation (`key_epoch`) advances. Cells from an older generation
  are dropped, so stragglers cannot revive the old session.
- After a reset, both ends call `handshake()` again.
- `close()` sends RESET, clears the session and refuses further sends and handshakes.

## Telemetry and statistics

`Bridge::telemetry()` returns a `tpt_tachyon_link::telemetry::Telemetry`, which
records sent and corrupt cells. `Bridge::stats()` counts datagrams, rejected cells,
duplicates, credit returns, authentication failures, replays and resets.

## Timing example

```sh
cargo run -p tpt-tachyon-eth-bridge --example timing --release -- 500
```

Measures sleep overshoot and loopback round-trip time on the host. These are
OS numbers, not link figures. Recorded results are in the timing doc.

## Testing

```sh
cargo test -p tpt-tachyon-eth-bridge
```

Tests cover the handshake on both ends (agreed contract fields match, roles are
Master and Follower), 4-lane intact in-order delivery with mixed VCs and sizes,
a handshake timeout when no peer exists, auth mode end to end, a mismatched key
dropping every data cell, a plain/auth pair refusing to negotiate, reset and
reconnect (with stragglers from the old session dropped), and `close` refusing work.

## Related crates

- [`tpt-tachyon-core`](../tpt-tachyon-core/README.md): cell format and contract
- [`tpt-tachyon-link`](../tpt-tachyon-link/README.md): credits, lanes and reordering
- [`tpt-tachyon-sim`](../tpt-tachyon-sim/README.md): the model this transport should match

## Licence

MIT OR Apache-2.0. See the [workspace README](../../README.md#licence).
