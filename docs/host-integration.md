<!-- SPDX-License-Identifier: MIT OR Apache-2.0 -->
# Host integration

Spec §19. Status: design only, plus the simulator.

- **Early prototype (§19.1).** Userspace runtime over UDP or raw Ethernet.
  UDP `eth-bridge` exists (`tpt-tachyon-eth-bridge`), tested on loopback. Raw
  Ethernet and the `tachyond` daemon are not built yet.
- **FPGA prototype (§19.2).** PCIe endpoint, DMA engine, BAR regions, interrupts.
  Phase 2, hardware-dependent.
- **Long-term presentation (§19.3).** Device-like endpoint, not a network socket.
  Options: a custom accelerator device, a PCIe bridge, an NVMe-like profile, and
  later a CXL-like memory-extension profile. The userspace API comes first.

The fast path must not use the host network stack (Phase 2 exit criterion).
The Phase 1 UDP prototype is a stepping stone and is not the final design.
