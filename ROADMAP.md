<!-- SPDX-License-Identifier: MIT OR Apache-2.0 -->
# Roadmap

Derived from spec §29. Status is as of this commit. Detailed tasks are in `todo.md`.

| Phase | Goal | Status |
|---|---|---|
| 0 | Specification and simulator | Core model, link layer, transaction layer, simulator, bench and trace tools: built and tested. TLA+ specs written, **not model-checked**. Hardware-dependent exit criteria open. |
| 1 | Software prototype | Partly done: UDP `eth-bridge` with handshake, credits and reordering (loopback tests). Not done: `tachyond` daemon, retransmission (needs D-14), raw Ethernet, profiles, remote buffer API, auth on the wire, stable multi-host link. |
| 2 | Hardware-adjacent prototype | Not started. Security (AEAD, key epochs) deferred to here. |
| 3 | Wireless PHY prototype | Not started. Requires hardware and a regulatory review. |
| 4 | Accelerator dock profile | Not started. |
| 5 | Custom interconnect research | Not started. |

Hard rule: never claim wireless RAM or DDR-equivalent latency (§4, §30).
