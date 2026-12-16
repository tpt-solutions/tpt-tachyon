<!-- SPDX-License-Identifier: MIT OR Apache-2.0 -->
# Reliability modes

Behaviour implemented in `tpt-tachyon-sim/src/engine.rs` and specified in
`spec.txt` §14. All figures below come from the simulator (`Source: sim`).

| Mode | CRC check | Retransmit | Delivery order | On failure |
|---|---|---|---|---|
| R0 raw stream | no | no | as arrived | corrupt cells delivered, counted in `Corrupt delivered` |
| R1 detect and drop | yes | no | as arrived | cell dropped, counted in `Lost cells` |
| R2 bounded retry | yes | up to `retry_limit` | as arrived | `Failed cells` after budget |
| R3 reliable ordered | yes | up to `retry_limit` | in order per VC | `Failed cells`; frontier advances past it |
| R4 protected control | yes | up to `retry_limit` | in order per VC | as R3; control cells duplicated on every active lane |

## Simulated comparison (dock config, 5 ms, seed 1)

Run `tpt-tachyon-sim run configs/four-lane-dock.yaml --reliability R<n> --workload retry-storm --duration 5ms` to reproduce.
The retry-storm workload raises BER by 1000×.

| Mode | Lost cells | Failed cells | Corrupt delivered | Incomplete messages |
|---|---:|---:|---:|---:|
| R1 | 122 | 0 | 0 | 43 |

The R0, R2 and R3 rows should be produced by the same command before they are
quoted. Do not quote numbers that were not generated from a committed config and seed.
