<!-- SPDX-License-Identifier: MIT OR Apache-2.0 -->
# Changelog

All notable changes to `tpt-tachyon-daemon`.

## [Unreleased]

### Added
- `tachyond serve`: session setup, a per-tick self-test (alloc, write, read back, DMA, free), status lines with link state and telemetry, and a final device summary.
- Options: `--lanes`, `--duration`, `--tick`, `--profile`, `--key`.
- Exit codes: 0 when all self-tests passed, 1 on failure, 2 on usage error.
