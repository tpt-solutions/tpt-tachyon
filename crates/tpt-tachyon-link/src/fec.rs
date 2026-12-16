// SPDX-License-Identifier: MIT OR Apache-2.0
//! Optional FEC hook (spec §9.2, §14 R4). **Cost model only**: no codec is
//! implemented in v0. The model lets the simulator charge bandwidth and
//! decode latency for FEC without committing to a code.

/// FEC cost parameters.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FecModel {
    /// Code rate numerator (useful bytes).
    pub useful: u16,
    /// Code rate denominator (transmitted bytes). `useful == denominator` means no FEC.
    pub transmitted: u16,
    /// Decode latency charged per cell, ns.
    pub decode_ns: u32,
}

impl FecModel {
    /// FEC disabled.
    pub const DISABLED: Self = Self {
        useful: 1,
        transmitted: 1,
        decode_ns: 0,
    };

    /// Validates the model (`0 < useful <= transmitted`).
    #[must_use]
    pub const fn is_valid(&self) -> bool {
        self.useful > 0 && self.useful <= self.transmitted
    }

    /// Bytes on the wire to carry `payload` useful bytes, rounded up.
    #[must_use]
    pub fn wire_bytes(&self, payload: usize) -> usize {
        let t = usize::from(self.transmitted);
        let u = usize::from(self.useful);
        (payload * t).div_ceil(u)
    }
}

#[cfg(test)]
mod tests {
    use super::FecModel;

    #[test]
    fn disabled_is_identity() {
        assert_eq!(FecModel::DISABLED.wire_bytes(256), 256);
        assert!(FecModel::DISABLED.is_valid());
    }

    #[test]
    fn overhead_rounds_up() {
        let m = FecModel {
            useful: 9,
            transmitted: 10,
            decode_ns: 50,
        };
        assert_eq!(m.wire_bytes(9), 10);
        assert_eq!(m.wire_bytes(10), 12);
    }
}
