// SPDX-License-Identifier: MIT OR Apache-2.0
//! Fault injection for the simulated channel (spec §23): link obstruction,
//! lane failure, retry storms (BER elevation) and thermal throttling.

/// Scheduled impairments applied during a simulation run.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Faults {
    /// Half-open windows `[start, end)` in ns during which all lanes are blocked.
    pub obstructions: Vec<(u64, u64)>,
    /// `(lane, time_ns)`: the lane is dead from `time_ns` onward.
    pub lane_failures: Vec<(u8, u64)>,
    /// Rate multiplier applied from `throttle_after_ns` onward.
    pub throttle: Option<(u64, f64)>,
    /// Multiplier applied to the configured BER (retry storms).
    pub ber_multiplier: f64,
}

impl Faults {
    /// No faults.
    #[must_use]
    pub fn none() -> Self {
        Self {
            ber_multiplier: 1.0,
            ..Self::default()
        }
    }

    /// End of the obstruction covering `t`, if any.
    #[must_use]
    pub fn obstruction_end(&self, t: u64) -> Option<u64> {
        self.obstructions
            .iter()
            .find(|(a, b)| *a <= t && t < *b)
            .map(|(_, b)| *b)
    }

    /// Whether any obstruction overlaps the transit interval `[start, end)`.
    #[must_use]
    pub fn obstructed_in(&self, start: u64, end: u64) -> bool {
        self.obstructions
            .iter()
            .any(|(a, b)| *a < end && start < *b)
    }

    /// Whether `lane` fails while a cell is in flight over `[start, end]`.
    #[must_use]
    pub fn lane_failed_in(&self, lane: u8, start: u64, end: u64) -> bool {
        self.lane_failures
            .iter()
            .any(|(l, at)| *l == lane && start < *at && *at <= end)
    }

    /// Lanes that have failed by time `t`.
    #[must_use]
    pub fn failed_by(&self, lane: u8, t: u64) -> bool {
        self.lane_failures
            .iter()
            .any(|(l, at)| *l == lane && *at <= t)
    }

    /// Rate multiplier in effect at `t`.
    #[must_use]
    pub fn rate_factor(&self, t: u64) -> f64 {
        match self.throttle {
            Some((after, f)) if t >= after => f,
            _ => 1.0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn obstruction_windows_are_half_open() {
        let f = Faults {
            obstructions: vec![(100, 200)],
            ..Faults::none()
        };
        assert_eq!(f.obstruction_end(100), Some(200));
        assert_eq!(f.obstruction_end(200), None);
        assert!(f.obstructed_in(90, 101));
        assert!(!f.obstructed_in(200, 300));
    }

    #[test]
    fn lane_failure_during_transit() {
        let f = Faults {
            lane_failures: vec![(2, 500)],
            ..Faults::none()
        };
        assert!(f.lane_failed_in(2, 400, 600));
        assert!(!f.lane_failed_in(2, 500, 600)); // failed before the cell started
        assert!(!f.lane_failed_in(1, 400, 600));
        assert!(f.failed_by(2, 500));
    }
}
