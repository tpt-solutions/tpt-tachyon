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

### Known limitations
- No retransmission (open decision D-14).
- Fixed 200 µs poll interval and one CREDIT cell per delivered cell.
- Loopback only; the wire carries no authentication.
