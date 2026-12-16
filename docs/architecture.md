<!-- SPDX-License-Identifier: MIT OR Apache-2.0 -->
# Architecture

Spec §8–9. Current crate layering (bottom to top):

```
tools/tpt-tachyon-ctl  tools/tpt-tachyon-bench  tools/tpt-tachyon-trace
        |                 |                  |
        +-----------------+------------------+
                          |
                   crates/tpt-tachyon-sim   (simulator, YAML config, workloads, metrics, trace)
                     |            |
        crates/tpt-tachyon-link   crates/tpt-tachyon-transaction
          (credits, schedule,     (read/write tracking, DMA, fence payloads,
           lanes, retry, ordering,  stream receive, doorbell/interrupt)
           clock, training, auth)     |
                     \           /
                  crates/tpt-tachyon-core  (cell format, opcodes, errors, session contract, CRC)

  crates/tpt-tachyon-eth-bridge: UDP PHY (cells over real sockets; Phase 1)
  crates/tpt-tachyon-profile-accel, crates/tpt-tachyon-profile-storage: placeholders (Phase 4)
```

Design rules that the code enforces:

- `tpt-tachyon-core`, `tpt-tachyon-link` and `tpt-tachyon-transaction` are `no_std`, use no
  heap allocation, and contain no `unsafe` code. Their state is bounded by const
  generics, which keeps them translatable to FPGA logic in Phase 2.
- The wire format is defined once (`formal/cell_schema/cell_header.txt`), and
  a test checks the encoder against it.
- Every number the simulator emits is tagged `Source: sim`.

Not yet built: the userspace daemon (`tachyond`), retransmission over the real
transport (D-14), raw Ethernet, and any hardware PHY. See `ROADMAP.md`.
