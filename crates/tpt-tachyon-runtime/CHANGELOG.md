<!-- SPDX-License-Identifier: MIT OR Apache-2.0 -->
# Changelog

All notable changes to `tpt-tachyon-runtime`. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/).

## [Unreleased]

### Added
- `attach_simulated_device`: connects a host to a simulated device on loopback, with optional `auth` mode.
- `Host`: `alloc`, `free`, `write`, `read`, `dma`, `doorbell`, `stream_send`, `interrupts_seen`, `bridge`.
- `SimulatedDevice` and `DeviceStats`: the remote endpoint, with buffer limits and bounds checks.
- `DeviceHandle`: `stats()` (live counters), `stop()` (graceful stop and final counters), and stop on drop.
- `wire` module: message header, operation list, DMA descriptor codec, status codes.
- `RuntimeError` with `Display` and `std::error::Error`.

### Known limitations
- Messages ride inside STREAM cells. Mapping to the spec's READ_REQ, WRITE and DMA_DESC cell opcodes is not done.
- No retransmission; auth is the placeholder tag.
