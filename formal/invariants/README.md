# Invariant map

Each invariant in spec §22.2 maps to a TLA+ predicate and to a Rust test.
The Rust tests run now. The TLA+ predicates still need TLC (see state_machine/README.md).

Property tests that mirror these invariants live in `crates/tpt-tachyon-link/tests/invariants.rs`:
`no_send_without_credit`, `credit_changes_stay_on_their_vc`,
`fences_order_work_as_the_model_says`, `every_sequence_is_acked_or_failed_exactly_once`,
and `at_least_one_lane_survives_degradation`. Each one checks the implementation
against a small model written from the rules in spec §17 and the TLA+ predicates.
A passing property test is evidence on random inputs. It is not a TLC result.

| Spec invariant | TLA+ | Rust test (crate) |
|---|---|---|
| No data cell sent without sufficient credits | `CreditRetry.tla` `CreditConservation`, guard in `Send` | `credit::tests::cannot_send_without_credit` (link); `engine::credit_window_limits_outstanding_cells` (sim) |
| Reliable ordered channel delivers in order or reports failure | `CreditRetry.tla` `InOrderOrFailure`, `AllResolvedAtEnd` | `lane::tests::reorder_delivers_in_order_and_dedups`; sim R3 path |
| Retried cell is never delivered twice | `CreditRetry.tla` `NoDuplicateDelivery` | `lane::tests::duplicate_while_buffered_is_suppressed`, `reorder_delivers_in_order_and_dedups`; `retry::tests::retransmits_then_exhausts_budget` |
| Fenced transaction cannot pass earlier incomplete transactions | `Ordering.tla` `FenceNotPassed`, `FenceNotPassedEarlier` | `ordering::tests::fence_cannot_pass_earlier_incomplete_work`, `later_traffic_cannot_pass_fence` |
| Control cells remain valid during data-lane degradation | Rule in lane manager (last lane never removed) | `lane::tests::last_lane_is_never_removed`, `degradation_keeps_at_least_one_lane_and_recovers`; property `invariants::at_least_one_lane_survives_degradation` (link) |
| VC isolation (bulk traffic cannot starve VC 0) | Strict-priority arbiter in sim engine | `engine::vc0_is_not_starved_by_bulk_traffic` (sim) |
