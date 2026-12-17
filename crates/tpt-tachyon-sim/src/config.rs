// SPDX-License-Identifier: MIT OR Apache-2.0
//! YAML link configuration (spec §23.1). Unknown keys are rejected so typos
//! cannot silently change a benchmark.

use serde::{Deserialize, Serialize};

/// Top-level file: `link: { ... }`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct File {
    /// The link definition.
    pub link: LinkConfig,
}

/// Simulated link parameters. Defaults give the 4-lane dock of spec §23.1.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct LinkConfig {
    /// Human-readable name.
    pub name: String,
    /// Nominal distance (informational; not used by the model).
    pub distance_m: f64,
    /// Number of bonded lanes (1..=8).
    pub lanes: u8,
    /// Per-lane rate, Gb/s.
    pub lane_rate_gbps: f64,
    /// Fixed propagation and processing latency, ns.
    pub base_latency_ns: u64,
    /// Uniform random extra propagation, ns (0..=jitter).
    pub jitter_ns: u64,
    /// Bit error rate per link bit.
    pub ber: f64,
    /// Usable slot length, ns.
    pub slot_ns: u32,
    /// Guard band after each slot, ns.
    pub guard_ns: u32,
    /// Retry window: cells that may be outstanding per virtual channel (credits).
    pub retry_window_cells: u16,
    /// Enable the FEC cost model (9/10 rate, 50 ns decode).
    pub fec: bool,
    /// Cell size in bytes: 64, 128, 256 or 512.
    pub cell_size: u16,
    /// Probability that a cell is lost in the channel.
    pub loss_probability: f64,
    /// Per-lane skew added to propagation, ns (missing entries are 0).
    pub lane_skew_ns: Vec<u64>,
    /// Retransmissions allowed per cell in R2/R3/R4.
    pub retry_limit: u8,
    /// Round trip used to detect a lost cell and retransmit, ns.
    /// Defaults to `2 * base_latency_ns + slot_ns`.
    pub retry_rtt_ns: Option<u64>,
    /// Seed for the deterministic generator.
    pub seed: u64,
    /// Frequency error of the receiver's arrival clock relative to the master,
    /// in ppm (positive: the receiver clock runs fast). Zero by default. Each
    /// arrival timestamp is scaled by this error, so measured latency drifts
    /// with elapsed time. Limited to ±1000 ppm.
    pub clock_drift_ppm: f64,
}

impl Default for LinkConfig {
    fn default() -> Self {
        Self {
            name: "desk-dock-60ghz".to_string(),
            distance_m: 0.5,
            lanes: 4,
            lane_rate_gbps: 25.0,
            base_latency_ns: 500,
            jitter_ns: 100,
            ber: 1.0e-9,
            slot_ns: 256,
            guard_ns: 16,
            retry_window_cells: 64,
            fec: false,
            cell_size: 256,
            loss_probability: 0.0,
            lane_skew_ns: vec![0, 5, 10, 15],
            retry_limit: 4,
            retry_rtt_ns: None,
            seed: 1,
            clock_drift_ppm: 0.0,
        }
    }
}

impl LinkConfig {
    /// Parses and validates a YAML document of the form `link: {...}`.
    ///
    /// # Errors
    /// Returns a message describing the YAML or validation failure.
    pub fn from_yaml(text: &str) -> Result<Self, String> {
        let file: File = serde_yaml_ng::from_str(text).map_err(|e| format!("config: {e}"))?;
        file.link.validate()?;
        Ok(file.link)
    }

    /// Checks value ranges.
    ///
    /// # Errors
    /// Returns a message naming the first invalid field.
    pub fn validate(&self) -> Result<(), String> {
        if self.lanes == 0 || self.lanes > 8 {
            return Err(format!("lanes must be 1..=8, got {}", self.lanes));
        }
        if !matches!(self.cell_size, 64 | 128 | 256 | 512) {
            return Err(format!(
                "cell_size must be 64, 128, 256 or 512, got {}",
                self.cell_size
            ));
        }
        if !(self.lane_rate_gbps > 0.0 && self.lane_rate_gbps.is_finite()) {
            return Err("lane_rate_gbps must be positive".to_string());
        }
        if self.slot_ns == 0 {
            return Err("slot_ns must be non-zero".to_string());
        }
        if !(0.0..1.0).contains(&self.ber) {
            return Err("ber must be in [0, 1)".to_string());
        }
        if !(0.0..1.0).contains(&self.loss_probability) {
            return Err("loss_probability must be in [0, 1)".to_string());
        }
        if self.retry_window_cells == 0 {
            return Err("retry_window_cells must be at least 1".to_string());
        }
        if self.lane_skew_ns.len() > usize::from(self.lanes) {
            return Err("lane_skew_ns has more entries than lanes".to_string());
        }
        if !(self.clock_drift_ppm.is_finite() && self.clock_drift_ppm.abs() <= 1000.0) {
            return Err("clock_drift_ppm must be within ±1000".to_string());
        }
        Ok(())
    }

    /// Retransmit round-trip in ns.
    #[must_use]
    pub fn rtt_ns(&self) -> u64 {
        self.retry_rtt_ns
            .unwrap_or(2 * self.base_latency_ns + u64::from(self.slot_ns))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spec_example_parses_with_defaults() {
        let yaml = "link:\n  name: desk-dock-60ghz\n  distance_m: 0.5\n  lanes: 4\n  lane_rate_gbps: 25\n  base_latency_ns: 500\n  jitter_ns: 100\n  ber: 1.0e-9\n  slot_ns: 256\n  retry_window_cells: 64\n  fec: false\n";
        let c = LinkConfig::from_yaml(yaml).unwrap();
        assert_eq!(c.lanes, 4);
        assert_eq!(c.cell_size, 256);
        assert_eq!(c.rtt_ns(), 1256);
    }

    #[test]
    fn unknown_keys_and_bad_values_are_rejected() {
        assert!(LinkConfig::from_yaml("link:\n  lanez: 4\n").is_err());
        assert!(LinkConfig::from_yaml("link:\n  cell_size: 100\n").is_err());
        assert!(LinkConfig::from_yaml("link:\n  lanes: 0\n").is_err());
    }
}
