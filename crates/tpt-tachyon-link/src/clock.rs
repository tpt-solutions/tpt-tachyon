// SPDX-License-Identifier: MIT OR Apache-2.0
//! Clock model: drift estimation from sync cells (spec §15.3).

/// One paired observation of the master clock and the local clock.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SyncSample {
    /// Local clock reading when the sync cell arrived, ns.
    pub local_ns: u64,
    /// Master clock value carried by the sync cell, ns.
    pub remote_ns: u64,
}

/// Estimates relative drift between the master and local clocks using the
/// first and most recent samples. Positive ppm means the master runs faster.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DriftEstimator {
    first: Option<SyncSample>,
    last: Option<SyncSample>,
}

impl DriftEstimator {
    /// Creates an estimator with no samples.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            first: None,
            last: None,
        }
    }

    /// Adds a sync sample. Samples must have non-decreasing local time.
    pub fn observe(&mut self, sample: SyncSample) {
        if self.first.is_none() {
            self.first = Some(sample);
        }
        self.last = Some(sample);
    }

    /// Estimated drift in parts per million, or `None` with fewer than two
    /// samples spanning a positive local interval.
    #[must_use]
    pub fn drift_ppm(&self) -> Option<i64> {
        let (a, b) = (self.first?, self.last?);
        let local = i128::from(b.local_ns) - i128::from(a.local_ns);
        if local <= 0 {
            return None;
        }
        let remote = i128::from(b.remote_ns) - i128::from(a.remote_ns);
        let ppm = (remote - local) * 1_000_000 / local;
        i64::try_from(ppm).ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn measures_known_drift() {
        let mut d = DriftEstimator::new();
        assert_eq!(d.drift_ppm(), None);
        d.observe(SyncSample {
            local_ns: 0,
            remote_ns: 0,
        });
        d.observe(SyncSample {
            local_ns: 1_000_000_000,
            remote_ns: 1_000_014_000,
        });
        assert_eq!(d.drift_ppm(), Some(14));
    }

    #[test]
    fn slow_master_gives_negative_drift() {
        let mut d = DriftEstimator::new();
        d.observe(SyncSample {
            local_ns: 100,
            remote_ns: 100,
        });
        d.observe(SyncSample {
            local_ns: 1_000_100,
            remote_ns: 1_000_000,
        });
        assert!(d.drift_ppm().unwrap() < 0);
    }
}
