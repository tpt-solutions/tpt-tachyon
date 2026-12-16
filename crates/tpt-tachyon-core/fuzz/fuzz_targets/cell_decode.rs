// SPDX-License-Identifier: MIT OR Apache-2.0
#![no_main]

use libfuzzer_sys::fuzz_target;
use tpt_tachyon_core::cell;

// The decoder must never panic on arbitrary input. Any accepted cell must
// re-encode to the same bytes (canonical form), which catches silent
// acceptance of non-canonical padding or reserved fields.
fuzz_target!(|data: &[u8]| {
    if let Ok((header, payload)) = cell::decode(data) {
        let size = match data.len() {
            64 => cell::CellSize::B64,
            128 => cell::CellSize::B128,
            256 => cell::CellSize::B256,
            512 => cell::CellSize::B512,
            _ => return,
        };
        let mut out = [0u8; 512];
        let n = cell::encode(&header, payload, size, &mut out).expect("accepted cell re-encodes");
        assert_eq!(&out[..n], data, "accepted cell is not canonical");
    }
});
