// SPDX-License-Identifier: MIT OR Apache-2.0
//! PHY profiles (spec §9.1). Only `sim` is implemented in this build; the
//! others are named so configs and docs can refer to them without ambiguity.

/// Supported PHY profile names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PhyProfile {
    /// Software simulator (this crate).
    Sim,
    /// Early prototype over wired Ethernet (Phase 1; not implemented).
    EthBridge,
    /// 802.11ay-like or custom 60 GHz radio (Phase 3; not implemented).
    Ghz60,
    /// Experimental 100–300 GHz link (Phase 5; not implemented).
    SubThz,
    /// Free-space optical link (Phase 5; not implemented).
    Optical,
    /// Very short-range package or board link (Phase 5; not implemented).
    NearField,
}

impl PhyProfile {
    /// Every profile, in spec order.
    pub const ALL: [PhyProfile; 6] = [
        PhyProfile::Sim,
        PhyProfile::EthBridge,
        PhyProfile::Ghz60,
        PhyProfile::SubThz,
        PhyProfile::Optical,
        PhyProfile::NearField,
    ];

    /// Spec name of the profile.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            PhyProfile::Sim => "sim",
            PhyProfile::EthBridge => "eth-bridge",
            PhyProfile::Ghz60 => "60ghz",
            PhyProfile::SubThz => "subthz",
            PhyProfile::Optical => "optical",
            PhyProfile::NearField => "nearfield",
        }
    }

    /// Whether this build can run the profile.
    #[must_use]
    pub const fn implemented(self) -> bool {
        matches!(self, PhyProfile::Sim)
    }
}

/// PHY abstraction (spec §9.1). The engine reads link timing only through this
/// trait, so a hardware or transport PHY can replace the simulator later.
pub trait Phy {
    /// The profile this PHY implements.
    fn profile(&self) -> PhyProfile;
    /// Per-lane raw rate, Gb/s.
    fn rate_gbps(&self) -> f64;
    /// Fixed propagation and processing latency, ns.
    fn base_latency_ns(&self) -> u64;
    /// Extra propagation for `lane` (skew), ns.
    fn lane_skew_ns(&self, lane: u8) -> u64;
    /// Upper bound of random extra propagation, ns.
    fn jitter_ns(&self) -> u64;
}

/// The `sim` PHY: parameters come from a [`crate::config::LinkConfig`].
#[derive(Clone, Copy, Debug)]
pub struct SimPhy<'a> {
    cfg: &'a crate::config::LinkConfig,
}

impl<'a> SimPhy<'a> {
    /// Wraps a configuration.
    #[must_use]
    pub const fn new(cfg: &'a crate::config::LinkConfig) -> Self {
        Self { cfg }
    }
}

impl Phy for SimPhy<'_> {
    fn profile(&self) -> PhyProfile {
        PhyProfile::Sim
    }
    fn rate_gbps(&self) -> f64 {
        self.cfg.lane_rate_gbps
    }
    fn base_latency_ns(&self) -> u64 {
        self.cfg.base_latency_ns
    }
    fn lane_skew_ns(&self, lane: u8) -> u64 {
        self.cfg
            .lane_skew_ns
            .get(usize::from(lane))
            .copied()
            .unwrap_or(0)
    }
    fn jitter_ns(&self) -> u64 {
        self.cfg.jitter_ns
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::LinkConfig;

    #[test]
    fn sim_phy_reports_config_values() {
        let cfg = LinkConfig::default();
        let phy = SimPhy::new(&cfg);
        assert_eq!(phy.profile(), PhyProfile::Sim);
        assert_eq!(phy.lane_skew_ns(1), 5);
        assert_eq!(phy.lane_skew_ns(9), 0);
        assert_eq!(phy.base_latency_ns(), cfg.base_latency_ns);
        assert_eq!(phy.rate_gbps(), cfg.lane_rate_gbps);
        assert_eq!(phy.jitter_ns(), cfg.jitter_ns);
    }

    #[test]
    fn only_the_sim_profile_is_implemented() {
        let names: Vec<&str> = PhyProfile::ALL.iter().map(|p| p.name()).collect();
        let mut unique = names.clone();
        unique.sort_unstable();
        unique.dedup();
        assert_eq!(unique.len(), names.len(), "profile names must be unique");
        for p in PhyProfile::ALL {
            assert_eq!(p.implemented(), p == PhyProfile::Sim, "{}", p.name());
        }
    }
}
