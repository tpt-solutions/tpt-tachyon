<!-- SPDX-License-Identifier: MIT OR Apache-2.0 -->
# Changelog

All notable changes to `tpt-tachyon-eth-bridge`. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and the crate uses
semantic versioning.

## [Unreleased]

### Added
- `Bridge`: one UDP socket per lane, bound on loopback, with `connect`, `local_addrs`, `poll`, `send`, `recv`, `recv_timeout`, `stats`, and `agreed`.
- Session handshake that exchanges 33-byte contracts in PING bodies on 256-byte cells, then negotiates (D-06, D-13).
- Round-robin lane striping, per-VC credit flow control with CREDIT return cells, and per-VC reordering with duplicate suppression.
- Windows handling for `ConnectionReset` on send and receive.
- `loopback` example with throughput output.
- Tests for handshake, striped in-order delivery across VCs, and handshake timeout.
- `with_key`: `auth` mode with a placeholder tag on data, CREDIT and RESET cells, and a per-VC replay window. `auth_failures` and `replays` counters.
- `reset()`, `close()` and `link_state()`, built on `tpt_tachyon_link::training`. Session generation (`key_epoch`) so cells from an old session are dropped after a reset.
- `telemetry()`: sent and corrupt cell counts, using `tpt_tachyon_link::telemetry`.
- `BridgeError` implements `Display` and `std::error::Error`, and `PartialEq`/`Eq`.
- `timing` example: sleep overshoot and loopback round trip on the host (see docs/timing-and-transports.md).

### Fixed
- A stream cell read in the same poll as the peer's PING was dropped. The data path now negotiates the session itself.
- A cell from an old session could be accepted after a reset. Epoch checks now drop it.
- A stream cell arriving with no agreed session returned an error that aborted the handshake. It is now counted and dropped.

### Known limitations
- No retransmission (open decision D-14).
- Fixed 200 µs poll interval and one CREDIT cell per delivered cell.
- Loopback only; the wire carries no authentication.
