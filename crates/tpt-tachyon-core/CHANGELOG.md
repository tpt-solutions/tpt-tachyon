<!-- SPDX-License-Identifier: MIT OR Apache-2.0 -->
# Changelog

All notable changes to `tpt-tachyon-core`. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/). The crate uses
semantic versioning. The wire version is separate and is tracked by
`ProtocolVersion` (currently 0.1).

## [Unreleased]

### Added
- Cell header (40 bytes, little-endian, D-01) with `encode` and `decode` for 64, 128, 256 and 512-byte cells.
- Optional payload CRC trailer, the `PAYLOAD_CRC` flag, and `payload_crc_required` per reliability mode (D-12).
- CRC-32/IEEE as a `const fn` with check value `0xCBF43926` (D-03).
- Opcode table, cell type binding, reserved later opcodes (`ATOMIC_CAS`, `ATOMIC_ADD`, `PREFETCH`, `CACHE_HINT`, `MEM_PAGE_REQ`) rejected in v0 (D-04).
- `FastPathContract` with validation, `negotiate`, and a 33-byte wire form (`to_wire`/`from_wire`, D-13).
- `ProtocolVersion` with one-byte wire form, acceptance and negotiation rules (D-02).
- Wire error codes (`WireCode`) for `ERROR` cells.
- Property tests, a formal layout test against `formal/cell_schema/cell_header.txt`, and a cargo-fuzz target in `fuzz/`.

### Known limitations
- The `alloc` feature is declared but unused.
- Security modes `Encrypted` and `Isolated` are represented but rejected by validation.
