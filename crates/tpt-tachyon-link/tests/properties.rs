// SPDX-License-Identifier: MIT OR Apache-2.0
//! Property tests mirroring the link-layer invariants (formal/invariants).

use proptest::prelude::*;
use tpt_tachyon_link::credit::{CreditError, CreditTable, NUM_VCS};
use tpt_tachyon_link::lane::{Inserted, ReorderBuffer};

proptest! {
    /// Reliable ordered: any arrival order (with duplicates) of cells 0..n is
    /// delivered exactly once each and in sequence order.
    #[test]
    fn reorder_delivers_each_cell_once_in_order(
        perm in Just((0u32..48).collect::<Vec<u32>>()).prop_shuffle(),
        dups in prop::collection::vec(0u32..48, 0..16),
    ) {
        let mut arrivals = perm.clone();
        arrivals.extend(dups);
        let mut rb: ReorderBuffer<64, u32> = ReorderBuffer::new(0);
        let mut delivered = Vec::new();
        for seq in arrivals {
            let r = rb.insert(seq, seq).unwrap();
            prop_assert!(r == Inserted::Buffered || r == Inserted::Duplicate);
            while let Some((s, _)) = rb.pop_ready() {
                delivered.push(s);
            }
        }
        prop_assert_eq!(delivered, (0u32..48).collect::<Vec<u32>>());
    }

    /// No data without credit, and available credits never exceed the limit.
    #[test]
    fn credits_stay_within_bounds(
        ops in prop::collection::vec((0u16..NUM_VCS as u16 + 2, 0u16..5, any::<bool>()), 0..200),
    ) {
        let limit = 6u16;
        let mut t = CreditTable::uniform(limit);
        for (vc, n, consume) in ops {
            let before = t.available(vc).ok();
            let result = if consume { t.try_consume(vc, n) } else { t.restore(vc, n) };
            match result {
                Ok(()) => {}
                Err(CreditError::Insufficient { available, .. }) => {
                    prop_assert_eq!(Some(available), before);
                    prop_assert_eq!(t.available(vc).ok(), before);
                }
                Err(CreditError::Overflow { limit: l, .. }) => {
                    prop_assert_eq!(l, limit);
                    prop_assert_eq!(t.available(vc).ok(), before);
                }
                Err(CreditError::InvalidVc(v)) => prop_assert_eq!(v, vc),
            }
            if let Ok(a) = t.available(vc) {
                prop_assert!(a <= limit);
            }
        }
    }
}
