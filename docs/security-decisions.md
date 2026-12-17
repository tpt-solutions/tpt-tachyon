<!-- SPDX-License-Identifier: MIT OR Apache-2.0 -->
# Security decisions: AEAD choice and key handling (Phase 2 prep)

Status: decision recorded. No cryptographic code is in the repository yet.
The threat model is in [`threat-model.md`](threat-model.md).

## AEAD candidates and licences

Licences and minimum Rust versions were read from the crates' metadata with
`cargo metadata`, from crates.io, on the development machine.

| Crate | Version | Licence (as declared) | `rust-version` |
|---|---|---|---|
| `chacha20poly1305` | 0.10.1 | Apache-2.0 OR MIT | not declared |
| `aes-gcm` | 0.10.3 | Apache-2.0 OR MIT | 1.56 |
| `chacha20` (dependency of the first) | 0.9.1 | Apache-2.0 OR MIT | 1.56 |
| `poly1305` (dependency of the first) | 0.8.0 | Apache-2.0 OR MIT | 1.56 |
| `ghash` (dependency of the second) | 0.5.1 | Apache-2.0 OR MIT | 1.56 |

Each is dual-licensed. The workspace policy in `deny.toml` accepts the MIT term.

## Decision

1. **Primary AEAD: ChaCha20-Poly1305** (`chacha20poly1305` crate, RFC 8439).
   - Software-friendly on CPUs without AES instructions, which covers the
     embedded and FPGA-adjacent targets in the roadmap.
   - Simple, bounded state. Fits the no-allocation, fixed-timing style of
     `tpt-tachyon-link`.
2. **Optional: AES-256-GCM** (`aes-gcm` crate) where the host has AES
   instructions and a profile asks for it. The contract negotiates which one applies.
   It is not mandatory.

This is a recommendation for Phase 2. Adding either crate to the workspace is
a separate change. It needs a licence check in CI (`cargo deny`) and an
independent review of the integration before use.

## Key handling (design, not yet implemented)

- **Key establishment:** not yet chosen. Options include an authenticated
  key agreement during pairing (QR, NFC, USB-C provisioning, physical button,
  manufacturer certificate or local admin approval, see `todo.md`). The
  pairing flow decides the key agreement. It is a separate decision.
- **Key epochs:** the cell header carries `key_epoch` (offset 10, spec §12.1,
  currently reserved). The bridge already uses it as a session generation for
  reset. Phase 2 must decide whether a rekey and a reset share one counter or
  use separate fields. Recommendation: separate fields, so a reset does not
  silently change keys.
- **Nonces:** must never repeat under one key. Use the per-VC sequence number
  together with the key epoch and a session salt. Do not rely on randomness alone.
- **Replay:** the existing 64-entry `ReplayWindow` (`tpt-tachyon-link::auth`)
  is the model. The AEAD version must check the counter before decryption
  work is accepted.

## What is not decided

- Which key agreement protocol to use.
- Whether inline and isolated modes (spec §21.2) use the same AEAD.
- The placeholder tag in `tpt-tachyon-link::auth` stays until the AEAD lands.
  It is not a MAC (D-11).
