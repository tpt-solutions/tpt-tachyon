# Formal state machines

| Module | Models | Rust mirror |
|---|---|---|
| `CreditRetry.tla` | Credits, bounded retry, reorder buffer, in-order delivery, explicit failure (R3) | `tpt-tachyon-link` credit, lane (`ReorderBuffer`), retry; `tpt-tachyon-sim` engine tests |
| `Ordering.tla` | Per-VC order, FENCE masks, posted traffic passing | `tpt-tachyon-link` `ordering.rs` tests |
| `LinkState.tla` | Training, degradation, recovery, reset | `tpt-tachyon-link` `training.rs` tests |

**Status: not model-checked.** The TLA+ tools (TLC) were not available in the
environment where these were written, so the specs have not been run. Running
them is a Phase 0 exit criterion. Once `tla2tools.jar` is available:

    java -cp tla2tools.jar tlc2.TLC -workers auto -deadlock -config CreditRetry.cfg CreditRetry.tla

A CI job for this is defined in `.github/workflows/ci.yml` (job `tlc`).
Each `.cfg` file needs its CONSTANT values (for example `N = 3`, `C = 2`,
`MaxRetries = 1`). The `.cfg` files are not yet written.
