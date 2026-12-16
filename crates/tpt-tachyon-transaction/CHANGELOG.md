<!-- SPDX-License-Identifier: MIT OR Apache-2.0 -->
# Changelog

All notable changes to `tpt-tachyon-transaction`. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and the crate uses
semantic versioning.

## [Unreleased]

### Added
- `PendingTable<N>` for non-posted transactions, with completion latency, duplicate and unknown-ID errors, and timeout error completions.
- `read` module: READ_REQ body codec and `ReadTracker`.
- `write` module: posted flag and non-posted write tracking.
- `dma` module: `DmaDescriptor` codec, `chunks` iterator, `cell_count`.
- `fence` module: FENCE body codec and mapping to `Kind::Fence`.
- `stream` module: `StreamReceiver` with loss, out-of-order and duplicate counters.
- `signal` module: `Doorbell` and INTERRUPT body codecs.

### Known limitations
- No scatter-gather lists.
- No atomic or prefetch operations (reserved opcodes).
