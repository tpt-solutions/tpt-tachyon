// SPDX-License-Identifier: MIT OR Apache-2.0
//! Link telemetry (todo: Phase 1 "Link telemetry").
//!
//! A bounded, allocation-free set of counters that a link endpoint updates as
//! it runs. [`Telemetry::snapshot`] turns them into the rates and estimates
//! the spec asks for: latency, jitter, BER, loss, lane skew, retry rate, and
//! thermal and beam quality where a PHY supplies them.
//!
//! Thermal and beam readings are not measured by this crate. The PHY reports
//! them through [`Telemetry::set_thermal_c_x10`] and [`Telemetry::set_beam_quality_pct`];
//! until then the snapshot reports `None`.

use tpt_tachyon_core::session::MAX_LANES;

/// Counters and gauges for one link endpoint.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Telemetry {
    cells_sent: u64,
    cells_delivered: u64,
    cells_corrupt: u64,
    cells_lost: u64,
    retransmits: u64,
    bits_per_cell: u32,
    latency_samples: u64,
    latency_sum_ns: u128,
    latency_min_ns: u64,
    latency_max_ns: u64,
    last_latency_ns: u64,
    jitter_ns: u64,
    lane_sum_ns: [u128; MAX_LANES as usize],
    lane_count: [u64; MAX_LANES as usize],
    thermal_c_x10: Option<i16>,
    beam_quality_pct: Option<u8>,
}

/// Derived view of [`Telemetry`]. Rates are in parts per million unless noted.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Snapshot {
    /// Mean one-way latency in ns, or `None` before any delivery.
    pub mean_latency_ns: Option<u64>,
    /// Minimum one-way latency in ns.
    pub min_latency_ns: Option<u64>,
    /// Maximum one-way latency in ns.
    pub max_latency_ns: Option<u64>,
    /// Smoothed jitter in ns (mean absolute change between successive deliveries).
    pub jitter_ns: u64,
    /// Spread between the slowest and fastest lane mean latency, in ns.
    pub lane_skew_ns: Option<u64>,
    /// Cells lost per million cells sent.
    pub loss_ppm: Option<u32>,
    /// Cells received corrupt per million cells sent.
    pub corrupt_ppm: Option<u32>,
    /// Retransmissions per million cells sent.
    pub retry_ppm: Option<u32>,
    /// Estimated bit error rate, from corrupt cells and the configured cell size.
    pub ber_estimate: Option<f64>,
    /// PHY-reported temperature in tenths of a degree Celsius.
    pub thermal_c_x10: Option<i16>,
    /// PHY-reported beam quality, 0..=100.
    pub beam_quality_pct: Option<u8>,
}

impl Telemetry {
    /// Creates empty telemetry for cells of `cell_bytes` bytes.
    #[must_use]
    pub const fn new(cell_bytes: u32) -> Self {
        Self {
            cells_sent: 0,
            cells_delivered: 0,
            cells_corrupt: 0,
            cells_lost: 0,
            retransmits: 0,
            bits_per_cell: cell_bytes.saturating_mul(8),
            latency_samples: 0,
            latency_sum_ns: 0,
            latency_min_ns: u64::MAX,
            latency_max_ns: 0,
            last_latency_ns: 0,
            jitter_ns: 0,
            lane_sum_ns: [0; MAX_LANES as usize],
            lane_count: [0; MAX_LANES as usize],
            thermal_c_x10: None,
            beam_quality_pct: None,
        }
    }

    /// Records one cell transmitted.
    pub fn on_sent(&mut self) {
        self.cells_sent = self.cells_sent.saturating_add(1);
    }

    /// Records a retransmission.
    pub fn on_retransmit(&mut self) {
        self.retransmits = self.retransmits.saturating_add(1);
    }

    /// Records a cell that failed its CRC.
    pub fn on_corrupt(&mut self) {
        self.cells_corrupt = self.cells_corrupt.saturating_add(1);
    }

    /// Records a cell that was given up on as lost.
    pub fn on_lost(&mut self) {
        self.cells_lost = self.cells_lost.saturating_add(1);
    }

    /// Records a delivered cell that travelled on `lane` with one-way `latency_ns`.
    pub fn on_delivered(&mut self, lane: u8, latency_ns: u64) {
        self.cells_delivered = self.cells_delivered.saturating_add(1);
        if self.latency_samples > 0 {
            // jitter += (|delta| - jitter) / 8, the same smoothing as the link's lane stats.
            let delta = latency_ns.abs_diff(self.last_latency_ns);
            let j = i128::from(self.jitter_ns);
            self.jitter_ns = (j + (i128::from(delta) - j) / 8) as u64;
        }
        self.last_latency_ns = latency_ns;
        self.latency_samples = self.latency_samples.saturating_add(1);
        self.latency_sum_ns = self.latency_sum_ns.saturating_add(u128::from(latency_ns));
        self.latency_min_ns = self.latency_min_ns.min(latency_ns);
        self.latency_max_ns = self.latency_max_ns.max(latency_ns);
        let i = usize::from(lane);
        if i < MAX_LANES as usize {
            self.lane_sum_ns[i] = self.lane_sum_ns[i].saturating_add(u128::from(latency_ns));
            self.lane_count[i] = self.lane_count[i].saturating_add(1);
        }
    }

    /// Stores the PHY's temperature reading, in tenths of a degree Celsius.
    pub fn set_thermal_c_x10(&mut self, value: i16) {
        self.thermal_c_x10 = Some(value);
    }

    /// Stores the PHY's beam quality reading, 0..=100 (values above 100 are clamped).
    pub fn set_beam_quality_pct(&mut self, value: u8) {
        self.beam_quality_pct = Some(value.min(100));
    }

    /// Computes the derived view.
    #[must_use]
    pub fn snapshot(&self) -> Snapshot {
        let ppm = |n: u64| -> Option<u32> {
            if self.cells_sent == 0 {
                return None;
            }
            let v = u128::from(n) * 1_000_000 / u128::from(self.cells_sent);
            Some(u32::try_from(v).unwrap_or(u32::MAX))
        };
        let (mean, min, max) = if self.latency_samples == 0 {
            (None, None, None)
        } else {
            let mean = self.latency_sum_ns / u128::from(self.latency_samples);
            (
                Some(u64::try_from(mean).unwrap_or(u64::MAX)),
                Some(self.latency_min_ns),
                Some(self.latency_max_ns),
            )
        };
        let lane_skew_ns = {
            let mut lo: Option<u64> = None;
            let mut hi: Option<u64> = None;
            for i in 0..MAX_LANES as usize {
                if self.lane_count[i] == 0 {
                    continue;
                }
                let v = u64::try_from(self.lane_sum_ns[i] / u128::from(self.lane_count[i]))
                    .unwrap_or(u64::MAX);
                lo = Some(lo.map_or(v, |x| x.min(v)));
                hi = Some(hi.map_or(v, |x| x.max(v)));
            }
            match (lo, hi) {
                (Some(l), Some(h)) => Some(h - l),
                _ => None,
            }
        };
        let ber_estimate = if self.cells_sent == 0 || self.bits_per_cell == 0 {
            None
        } else {
            Some(
                self.cells_corrupt as f64
                    / (self.cells_sent as f64 * f64::from(self.bits_per_cell)),
            )
        };
        Snapshot {
            mean_latency_ns: mean,
            min_latency_ns: min,
            max_latency_ns: max,
            jitter_ns: self.jitter_ns,
            lane_skew_ns,
            loss_ppm: ppm(self.cells_lost),
            corrupt_ppm: ppm(self.cells_corrupt),
            retry_ppm: ppm(self.retransmits),
            ber_estimate,
            thermal_c_x10: self.thermal_c_x10,
            beam_quality_pct: self.beam_quality_pct,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_telemetry_reports_nothing() {
        let s = Telemetry::new(256).snapshot();
        assert_eq!(s.mean_latency_ns, None);
        assert_eq!(s.loss_ppm, None);
        assert_eq!(s.ber_estimate, None);
        assert_eq!(s.thermal_c_x10, None);
        assert_eq!(s.beam_quality_pct, None);
    }

    #[test]
    fn rates_are_per_million_cells_sent() {
        let mut t = Telemetry::new(256);
        for _ in 0..1000 {
            t.on_sent();
        }
        t.on_lost();
        t.on_retransmit();
        t.on_retransmit();
        let s = t.snapshot();
        assert_eq!(s.loss_ppm, Some(1000));
        assert_eq!(s.retry_ppm, Some(2000));
    }

    #[test]
    fn latency_min_max_mean_and_lane_skew() {
        let mut t = Telemetry::new(256);
        t.on_delivered(0, 800);
        t.on_delivered(1, 900);
        t.on_delivered(0, 1000);
        let s = t.snapshot();
        assert_eq!(s.min_latency_ns, Some(800));
        assert_eq!(s.max_latency_ns, Some(1000));
        assert_eq!(s.mean_latency_ns, Some(900));
        assert!(s.lane_skew_ns.is_some());
    }

    #[test]
    fn ber_uses_cell_bits() {
        let mut t = Telemetry::new(256);
        for _ in 0..10 {
            t.on_sent();
        }
        t.on_corrupt();
        let ber = t.snapshot().ber_estimate.unwrap();
        assert!((ber - 1.0 / (10.0 * 2048.0)).abs() < 1e-12);
    }

    #[test]
    fn phy_readings_pass_through_and_beam_is_clamped() {
        let mut t = Telemetry::new(64);
        t.set_thermal_c_x10(523);
        t.set_beam_quality_pct(250);
        let s = t.snapshot();
        assert_eq!(s.thermal_c_x10, Some(523));
        assert_eq!(s.beam_quality_pct, Some(100));
    }
}
