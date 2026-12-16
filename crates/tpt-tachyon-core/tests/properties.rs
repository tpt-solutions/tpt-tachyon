// SPDX-License-Identifier: MIT OR Apache-2.0
//! Property tests: encode/decode round-trip, and the decoder never panics.

use proptest::prelude::*;
use tpt_tachyon_core::cell::{self, CellSize, Header};
use tpt_tachyon_core::opcode::Opcode;

fn arb_opcode() -> impl Strategy<Value = Opcode> {
    (0usize..Opcode::ALL.len()).prop_map(|i| Opcode::ALL[i])
}

fn arb_size() -> impl Strategy<Value = CellSize> {
    prop::sample::select(CellSize::ALL.to_vec())
}

proptest! {
    #[test]
    fn encode_decode_roundtrip(
        op in arb_opcode(),
        size in arb_size(),
        vc in 0u16..cell::MAX_VC,
        seq in any::<u32>(),
        txn in any::<u64>(),
        addr in any::<u64>(),
        fl in 0u32..16,
        epoch in any::<u8>(),
        payload in prop::collection::vec(any::<u8>(), 0..=472),
    ) {
        let max = size.max_payload(fl);
        let payload = &payload[..payload.len().min(max)];
        let mut h = Header::new(op, vc, seq, payload.len() as u16);
        h.transaction_id = txn;
        h.address_or_tag = addr;
        h.flags = fl;
        h.key_epoch = epoch;
        let mut buf = [0u8; 512];
        let n = cell::encode(&h, payload, size, &mut buf).unwrap();
        let (back, p) = cell::decode(&buf[..n]).unwrap();
        prop_assert_eq!(back, h);
        prop_assert_eq!(p, payload);
    }

    #[test]
    fn decoder_never_panics_on_arbitrary_bytes(
        len in prop::sample::select(vec![0usize, 1, 40, 63, 64, 65, 128, 256, 511, 512]),
        bytes in prop::collection::vec(any::<u8>(), 512),
    ) {
        let _ = cell::decode(&bytes[..len]);
    }

    #[test]
    fn single_bit_flip_in_header_is_always_detected(
        op in arb_opcode(),
        bit in 0usize..(36 * 8),
    ) {
        let h = Header::new(op, 1, 7, 0);
        let mut buf = [0u8; 64];
        cell::encode(&h, &[], CellSize::B64, &mut buf).unwrap();
        buf[bit / 8] ^= 1 << (bit % 8);
        prop_assert!(cell::decode(&buf).is_err());
    }
}
