<!-- SPDX-License-Identifier: MIT OR Apache-2.0 -->
# Timing, time sync and transports (Phase 1)

This document states what the Phase 1 software link can and cannot do with
timing, based on measurements on the development machine. The numbers are
**host-OS measurements, not link measurements and not hardware figures**.

## Measured on this machine

Command (release build, 500 samples):

```sh
cargo run -p tpt-tachyon-eth-bridge --example timing --release -- 500
```

Machine: Windows 11, the development workstation, loopback interface only.

| Measurement | Median | p99 | Max |
|---|---|---|---|
| `thread::sleep(200 µs)` overshoot | 341 µs | 841 µs | 1109 µs |
| Loopback round trip, one 64-byte message (one cell) on the eth-bridge | 2191 µs | 2750 µs | 3049 µs |

## What this means

1. **Slot timing is not achievable with the current transport.** The superframe
   model in `tpt-tachyon-link` uses slots of about 256 ns. The eth-bridge
   wakes its polling loop with `sleep(200 µs)`, which overshoots by hundreds of
   microseconds at the median and by about a millisecond at p99. Timing across
   lanes is therefore set by the OS scheduler, not by the slot plan.
2. **Latency figures from the eth-bridge are not comparable to the simulator.**
   The simulator's 784 ns median for a 256-byte cell (`docs/latency-budget.md`)
   is a model. The bridge's round trip is milliseconds on this OS. Do not put
   bridge numbers in the latency budget.
3. **The bridge is good for correctness work, not timing work.** Session setup,
   striping, credits, reordering, reset, authentication and the runtime API
   are all testable over it. Timing-dependent claims wait for a real-time or
   hardware path (Phase 2).
4. **Jitter limits to state in any demo:** the polling interval adds up to
   about 1 ms of wake-up jitter per hop on this machine. Measured values may
   vary with CPU load and power settings. Re-run the example on each machine
   used for a demo, and record the output with the demo.

## Time synchronisation

`tpt-tachyon-link::clock` contains the model: sync-cell bodies (`encode_sync_body`,
`decode_sync_body`), drift estimation (`DriftEstimator`), and a slave clock that
maps local time to master time with drift correction (`SlaveClock`). Duplicated
or reordered sync cells are ignored.

What is **not** done: sync cells are not exchanged over the eth-bridge. The
master does not send them and the follower does not use them. The model is
tested in isolation, and the simulator applies a receiver clock error
(`clock_drift_ppm`). Synchronisation over a real transport is open in
`todo.md`.

## Raw Ethernet transport (not started)

The eth-bridge uses UDP sockets. A raw Ethernet transport would send cells
directly in Ethernet frames, through AF_PACKET on Linux or a capture driver on
Windows. Decision: **not started**. Before work begins, check the licence of
each capture option. The options considered:

| Option | Platform | Licence note to check before use |
|---|---|---|
| AF_PACKET via `libc` | Linux | `libc` is MIT OR Apache-2.0. Needs root or `CAP_NET_RAW`. |
| `pcap` crate | Linux, Windows | MIT. Needs the libpcap or Npcap library. |
| Npcap (Windows) | Windows | Npcap's free licence does not allow redistribution. Shipping it with a product needs a separate OEM licence. Confirm before any dependency. |

No raw-socket code exists in this repository, so nothing is licensed or
distributed for it yet.

## Reliability over the bridge

The bridge does not retransmit (open decision D-14: the spec has no ACK
opcode). A lost cell is lost. Recovery needs a protocol decision first.
