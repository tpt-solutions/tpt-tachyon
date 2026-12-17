<!-- SPDX-License-Identifier: MIT OR Apache-2.0 -->
# Changelog

All notable changes to `tpt-tachyon-ctl`.

## [Unreleased]

### Added
- `tachyonctl` binary with `link status`, `link lanes`, `train`, `trace` and `bench`, running against the simulator.
- `discover` and `pair` as placeholders that exit with code 3.
- `profile attach [--profile dma|stream] [--lanes N]`: opens a session to the simulated device on loopback and runs a write/read-back and DMA check.
- `link status` reports the configured clock drift.
