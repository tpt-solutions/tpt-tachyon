<!-- SPDX-License-Identifier: MIT OR Apache-2.0 -->
# Spec decisions (spec §33)

These decisions are implemented in code and pinned by tests. Each is
referenced by its `D-` number in the source. A change here requires a
matching change in `spec.txt` / `SPEC.md`, the code, and the tests.

| ID | Decision | Where it lives |
|---|---|---|
| D-01 | Fixed 40-byte header, little-endian, byte layout as in the table below | `tpt-tachyon-core/src/cell.rs`, `formal/cell_schema/cell_header.txt` |
| D-02 | Protocol version: one byte, major<<4 \| minor. Accept same major and minor ≤ local. Sessions take the lower minor. | `tpt-tachyon-core/src/version.rs` |
| D-03 | CRC-32/IEEE (zlib polynomial, check value `0xCBF43926`). Covers header bytes 0..36. Optional payload CRC in the last 4 bytes of the cell. | `tpt-tachyon-core/src/crc.rs`, `cell.rs` |
| D-04 | Opcodes as in §13; each opcode is bound to one cell type (Control / Transaction / Data). Later-version opcodes are rejected as `ReservedOpcode`. | `tpt-tachyon-core/src/opcode.rs` |
| D-05 | Cell sizes 64/128/256/512 B. Each side offers a set; the largest common size is chosen. Max payload = size − 40 − (4 if payload CRC). | `cell.rs`, `session.rs` |
| D-06 | Fast-path contract negotiation: versions take the minimum minor; opcodes are intersected; reliability per VC, security mode, profile must match exactly; clock roles must differ; lanes, rate, retry limit and reorder window take the minimum. | `tpt-tachyon-core/src/session.rs` |
| D-07 | Lane striping: cell *n* goes to the *(n mod active)*-th active lane. The active set comes from the lane manager. | `tpt-tachyon-link/src/lane.rs` |
| D-08 | Lane health: a lane is removed when its error rate or jitter exceeds policy. The last active lane is never removed. A lane is reinstated explicitly and its statistics reset. | `tpt-tachyon-link/src/lane.rs` |
| D-09 | Retry: retransmit interval `rto`, bounded attempts, hard deadline. Expiry reports `Timeout`. Budget exhaustion reports `RetryExhausted`. Duplicates are suppressed by the receive reorder buffer. | `tpt-tachyon-link/src/retry.rs`, `lane.rs` |
| D-14 | **Decided (recommended option), not yet implemented.** Cumulative acknowledgement rides on the existing CREDIT opcode (VC 0) as an extension carrying the highest in-order sequence per VC. No new ACK opcode, so the opcode table stays as it is. Retransmission over the eth-bridge is the follow-up that uses it. | Planned: `tpt-tachyon-core/src/opcode.rs` body format, `tpt-tachyon-eth-bridge` |
| D-15 | **Added.** `SYNC = 0x0004`, a control-cell opcode (VC 0) whose body is `master_ns u64 LE, seq u32 LE`. Enabled in every profile. Appended at the end of `Opcode::ALL` so existing mask bit positions are unchanged. | `tpt-tachyon-core/src/opcode.rs`, `session.rs`, `tpt-tachyon-link/src/clock.rs` (`MasterClock`, `SlaveClock`) |
| D-16 | **Kept.** `key_epoch` (byte 10) stays as the key/session generation field. The eth-bridge uses it to reject cells from an old session after RESET. Revisit when session key establishment lands (Phase 2); a separate key-identifier field is the likely change then. | `tpt-tachyon-eth-bridge/src/lib.rs` |
| D-17 | **Recommended for Phase 2.** HDL: Verilog-2001 subset (synthesizable, widest vendor and open-tool support). Simulation with Verilator. Tool licences must be reviewed before use (not yet done); no HDL code is in the repo. | Not implemented |
| D-18 | **Decided.** Trace format v1 (text, `docs/trace-format.md`) is the final Phase 1 format. A binary or compact format is deferred until a measured need exists. | `tpt-tachyon-sim/src/trace.rs`, `docs/trace-format.md` |
| D-19 | **Accepted.** MSRV 1.88 (required by the proptest dev-dependency). BSL-1.0 stays allowed in `deny.toml`, but only as the chosen alternative of `ryu` (Apache-2.0 OR BSL-1.0). | `Cargo.toml`, `deny.toml` |
| D-20 | **Decided.** Do not tag `v0.1.0` yet. The Phase 1 exit item "stable virtual link over Ethernet" is open (loopback only). Tag and publish after that item and the licence audit are done. | `todo.md` |
| D-10 | Link state machine: Down → Discover → Training → Up ⇄ Degraded → Down. RESET is accepted from any state and returns to Down. Undefined transitions are rejected. | `tpt-tachyon-link/src/training.rs` |
| D-11 | Control-plane authentication is a **placeholder** keyed checksum with a 64-entry replay window. It is not cryptographic and is replaced in Phase 2. | `tpt-tachyon-link/src/auth.rs` |
| D-12 | Payload CRC: optional in R0, required in R1–R4 (spec §14). | `tpt-tachyon-core/src/session.rs` (`payload_crc_required`) |
| D-13 | Session-setup wire form of a contract: 33 bytes (version, opcodes, size set, lanes, rate, retry limit, reorder window, security, clock, profile, per-VC reliability). Sent as the body of a PING on a 256 B bootstrap cell. Each side's agreed contract carries its own clock role. | `tpt-tachyon-core/src/session.rs` (`to_wire`, `from_wire`), `tpt-tachyon-eth-bridge` |

## Header layout (D-01)

| Offset | Size | Field |
|---:|---:|---|
| 0 | 1 | version |
| 1 | 1 | cell_type |
| 2 | 2 | opcode |
| 4 | 2 | header_len (40) |
| 6 | 2 | payload_len |
| 8 | 2 | virtual_channel (0..=15) |
| 10 | 1 | key_epoch (carried; zero in plain mode) |
| 11 | 1 | reserved (must be zero) |
| 12 | 4 | sequence |
| 16 | 8 | transaction_id |
| 24 | 8 | address_or_tag |
| 32 | 4 | flags |
| 36 | 4 | header_crc |
| 40 | … | payload, zero padding, optional payload CRC (last 4 bytes) |

Flags (v0): bit 0 PAYLOAD_CRC, bit 1 LAST_IN_TXN, bit 2 POSTED, bit 3 DUPLICATE.
Bits 4–31 are reserved and must be zero. Security fields are reserved for the
auth and encrypted modes: `key_epoch` now, and nonce or replay counter in the
payload of the control plane.

## Transport status (Phase 1)

`tpt-tachyon-eth-bridge` carries cells over UDP, one socket per lane, on loopback in
the tests. It covers the handshake, lane striping, credits, and per-VC reordering with duplicate
suppression. It does not retransmit (D-14). Windows reports ICMP port-unreachable
as `ConnectionReset` on the next receive. The bridge treats that as "no datagram",
because the loss-tolerant modes accept a lost cell.

## Other decisions

- **Virtual channels.** 16 channels are addressable (0–15). §18 defaults apply to 0–5. VC 0 must be R4 (checked in `FastPathContract::validate`). VCs 6–15 default to R3.
- **Ordering (§17).** Implemented in `ordering.rs`. A fence blocks later traffic on its mask and cannot pass earlier work on that mask. Posted traffic may pass unless fenced.
- **Reset and errors.** RESET returns the link to Down. ERROR cells carry the 16-bit wire codes in `tpt-tachyon-core/src/error.rs` (`WireCode`).
- **Reliability modes (§14).** R0 has no CRC check, so corrupt cells are delivered and counted. R1 drops corrupt cells. R2 retransmits within a budget, unordered. R3 retransmits and delivers in order per VC. R4 is R3 plus duplicated control cells on every active lane.
- **Latency accounting (§15.4, §26).** The simulator reports each component: queue, slot, serialization, propagation, retry and reorder. See `docs/latency-budget.md`.
- **Clock (§15.3).** `MasterClock` builds SYNC bodies, `SlaveClock` applies them and estimates drift (`DriftEstimator`). The simulator applies a configured drift to arrival times (`clock_drift_ppm`). SYNC cells are not yet sent over a live transport.
- **Security modes (§21.3).** Plain and auth are implemented. Encrypted and isolated are rejected by validation.
- **Device profiles (§20).** Each profile has an allowed-opcode mask (`Profile::allowed_opcodes`).
