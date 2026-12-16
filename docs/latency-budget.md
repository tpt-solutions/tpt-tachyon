<!-- SPDX-License-Identifier: MIT OR Apache-2.0 -->
# Latency budget

Spec §15.4 and §26. Every implementation publishes its budget, and every number
below is tagged with its source.

## Components

`total = queue + slot + serialization + propagation + phy + mac + retry + reorder`

The simulator measures queue, slot, serialization, propagation (including skew
and jitter), retry and reorder. PHY and MAC processing are not modelled, so they are zero.

## Measured in simulation (`Source: sim`)

Dock config (`configs/four-lane-dock.yaml`), 256 B messages at one per 10 µs, R2, seed 1:

| Component | Mean ns (per cell) |
|---|---:|
| queue | 0.0 |
| slot wait | 128.0 |
| serialization | 82.0 |
| propagation (base + skew + jitter) | 557.4 |
| retry | 0.0 |
| reorder | 0.0 |
| **median message latency** | **784 ns** |
| P99 message latency | 937 ns |

Reproduce with `tachyon-bench latency --payload 256B --duration 60s --reliability R2`.

## Target budget (not measured; the spec §26 example)

| Component | ns |
|---|---:|
| queue wait | 200 |
| slot wait | 300 |
| serialization | 100 |
| propagation | 2 |
| PHY processing | 800 |
| MAC processing | 300 |
| CRC / retry logic | 200 |
| reorder buffer | 100 |
| **total** | **2002** |

This is a target for a future ASIC or FPGA implementation. It is not a result.
The simulator's propagation model (500 ns base) does not match the 2 ns line
above. Separate sim, prototype and ASIC budgets must be published when each exists.
