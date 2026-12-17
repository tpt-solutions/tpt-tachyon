<!-- SPDX-License-Identifier: MIT OR Apache-2.0 -->
# Threat model (draft)

Status: **draft**. Written from the code and the spec as they stand. It has
not been reviewed by a security specialist. Until one has reviewed it, treat
the security claims as unverified.

## What is protected

| Asset | Why it matters |
|---|---|
| Data moved between host and device (buffers, streams, DMA) | Confidentiality and integrity of the payload |
| Control traffic (reset, credits, doorbells, interrupts) | A forged control message can stall, reset or corrupt a session |
| Session keys and pairing material | Compromise lets an attacker impersonate a paired device |
| Device identity and capability grants | Decide which devices a host trusts |
| Availability of the link | The link is a shared radio medium, open to jamming |

## Trust boundaries

- **Radio or wire between host and device.** Anyone in range can see and inject
  frames. This is the main boundary. Treat it as hostile.
- **Host software** and **device firmware.** Each side trusts its own code. A
  compromised peer is an adversary, not a trusted party.
- **Pairing.** The only step where the two sides are supposed to establish trust. Not yet designed.

## Adversaries

1. **Passive eavesdropper** within radio range. Reads all frames.
2. **Active injector.** Forges, modifies, or replays cells.
3. **Jammer** or obstruction. Denies service without reading anything.
4. **Malicious device.** A paired-looking device that sends hostile replies
   (bad lengths, out-of-range buffer ids, a stream flood).
5. **Malicious host** or a host app. Tries to read or change another app's buffers.
6. **Physical attacker** with access to a device (out of scope for this draft).

## Current state of each mode

| Mode | Confidentiality | Integrity | Replay protection | Notes |
|---|---|---|---|---|
| `plain` (lab only) | None | CRC-32 only, which detects errors but not forgery | None | Anyone in range can inject cells. |
| `auth` in `eth-bridge` and runtime | None | **Placeholder keyed checksum, not cryptographic** (D-11) | Per-VC 64-entry window | Stops accidental corruption and naive forgery. A determined attacker can forge tags. |
| `encrypted`, `isolated` | Not implemented | Not implemented | Not implemented | Spec modes; no code. |

Do not present `auth` as secure. It is a test harness for the message path.

## Threats and their status

| # | Threat | Adversary | Mitigation today | Planned |
|---|---|---|---|---|
| T1 | Read payloads off the air | 1 | None | AEAD encryption (see `security-decisions.md`) |
| T2 | Inject or modify cells | 2 | CRC-32 (accidental only); placeholder tag | AEAD with a session key |
| T3 | Replay a captured cell or credit | 2 | 64-entry window per VC for data; credits not windowed | Counter-based nonce and window inside the AEAD |
| T4 | Forge a RESET to tear down a session | 2 | RESET is tagged in auth mode | AEAD-protected control plane |
| T5 | Stall the link by jamming | 3 | Lane degradation keeps at least one lane (§11.3) | Out of scope for the protocol; a physical-layer problem |
| T6 | Overflow buffers with oversized or many requests | 4 | Device limits: 64 buffers, 16 MiB each, 64 MiB total; bounds checks on every access | Quotas per host |
| T7 | Host reads another host's buffer | 5 | Single host in the runtime; no multi-tenant access control | Capability grants per buffer (future) |
| T8 | Unpaired device joins a session | 2, 4 | Not checked: the handshake is plain | Pairing and device identity (see `todo.md`) |
| T9 | Stream flood exhausts memory on the device | 4 | Device stream buffer is unbounded | A cap on stream bytes held |
| T10 | Pending-reply queue grows without bound on the host | 4 | None; unbounded | A cap with an error on overflow |

T9 and T10 are concrete gaps in the current code, not just theory. They are
recorded so they are fixed before any untrusted device is supported.

## Assumptions

- The radio hardware is not the attacker's. The attacker uses ordinary radios.
- The host OS and its key store are not compromised.
- Keys are not yet established by any mechanism. Until pairing exists, no
  deployment may assume a trusted peer.

## Out of scope for this draft

- Side channels in the placeholder checksum (it is not a real MAC).
- Physical tampering with devices.
- Regulatory and RF-safety matters (covered elsewhere, spec §28).

## Next steps

1. Independent review of this document by a security specialist.
2. Decide the key agreement (pairing flow) and key epoch layout.
3. Implement the AEAD path behind the existing `auth` interface.
4. Fix T9 and T10.
