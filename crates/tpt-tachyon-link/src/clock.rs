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

/// Length of a SYNC cell body: `master_ns: u64 LE`, `seq: u32 LE`.
pub const SYNC_BODY_LEN: usize = 12;

/// Encodes a SYNC cell body carrying the master clock reading and a sequence number.
#[must_use]
pub fn encode_sync_body(master_ns: u64, seq: u32) -> [u8; SYNC_BODY_LEN] {
    let m = master_ns.to_le_bytes();
    let s = seq.to_le_bytes();
    [
        m[0], m[1], m[2], m[3], m[4], m[5], m[6], m[7], s[0], s[1], s[2], s[3],
    ]
}

/// Decodes a SYNC cell body into `(master_ns, seq)`.
///
/// # Errors
/// [`tpt_tachyon_core::error::Error::MalformedBody`] if the body is not exactly 12 bytes.
pub fn decode_sync_body(body: &[u8]) -> Result<(u64, u32), tpt_tachyon_core::error::Error> {
    if body.len() != SYNC_BODY_LEN {
        return Err(tpt_tachyon_core::error::Error::MalformedBody(
            "SYNC body must be 12 bytes",
        ));
    }
    let mut m = [0u8; 8];
    m.copy_from_slice(&body[..8]);
    let mut s = [0u8; 4];
    s.copy_from_slice(&body[8..]);
    Ok((u64::from_le_bytes(m), u32::from_le_bytes(s)))
}

/// Master side of the clock model: produces SYNC bodies with an increasing
/// sequence number. The caller supplies the master time, so the model is
/// deterministic and testable without a real timer.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MasterClock {
    seq: u32,
}

impl MasterClock {
    /// Creates a master clock whose first SYNC carries sequence 1.
    #[must_use]
    pub const fn new() -> Self {
        Self { seq: 0 }
    }

    /// Sequence number of the most recent SYNC (0 before the first).
    #[must_use]
    pub const fn last_seq(&self) -> u32 {
        self.seq
    }

    /// Builds the next SYNC body for master time `now_ns`.
    pub fn next_sync(&mut self, now_ns: u64) -> [u8; SYNC_BODY_LEN] {
        self.seq = self.seq.wrapping_add(1);
        encode_sync_body(now_ns, self.seq)
    }
}

/// Maps local time onto master time using the most recent sync sample and the
/// estimated drift. Before the first sync no mapping is possible.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SlaveClock {
    drift: DriftEstimator,
    anchor: Option<SyncSample>,
    last_seq: Option<u32>,
}

impl SlaveClock {
    /// Creates a slave clock with no synchronisation yet.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            drift: DriftEstimator::new(),
            anchor: None,
            last_seq: None,
        }
    }

    /// Applies a SYNC cell. A cell whose sequence number does not advance is
    /// ignored, so a duplicated or reordered SYNC cannot move the clock backwards.
    /// Returns `false` when the cell was ignored.
    pub fn on_sync(&mut self, local_ns: u64, master_ns: u64, seq: u32) -> bool {
        if let Some(last) = self.last_seq {
            let delta = seq.wrapping_sub(last);
            if delta == 0 || delta > u32::MAX / 2 {
                return false;
            }
        }
        let sample = SyncSample {
            local_ns,
            remote_ns: master_ns,
        };
        self.drift.observe(sample);
        self.anchor = Some(sample);
        self.last_seq = Some(seq);
        true
    }

    /// Estimated drift in ppm, see [`DriftEstimator::drift_ppm`].
    #[must_use]
    pub fn drift_ppm(&self) -> Option<i64> {
        self.drift.drift_ppm()
    }

    /// Converts a local timestamp to master time, correcting for the estimated
    /// drift. Returns `None` before the first sync or for times before the anchor.
    #[must_use]
    pub fn to_master(&self, local_ns: u64) -> Option<u64> {
        let a = self.anchor?;
        if local_ns < a.local_ns {
            return None;
        }
        let elapsed = i128::from(local_ns - a.local_ns);
        let ppm = i128::from(self.drift.drift_ppm().unwrap_or(0));
        let master = i128::from(a.remote_ns) + elapsed + elapsed * ppm / 1_000_000;
        u64::try_from(master).ok()
    }
}

#[cfg(test)]
mod sync_tests {
    use super::*;

    #[test]
    fn sync_body_round_trip() {
        let body = encode_sync_body(0x0102_0304_0506_0708, 9);
        assert_eq!(decode_sync_body(&body), Ok((0x0102_0304_0506_0708, 9)));
        assert!(decode_sync_body(&body[..11]).is_err());
    }

    #[test]
    fn slave_corrects_for_drift() {
        let mut c = SlaveClock::new();
        assert_eq!(c.to_master(10), None);
        assert!(c.on_sync(0, 0, 1));
        assert!(c.on_sync(1_000_000_000, 1_000_000_000 + 50_000, 2));
        // Master runs 50 ppm fast: 2 s of local time maps to 2 s + 100 us.
        assert_eq!(c.drift_ppm(), Some(50));
        assert_eq!(c.to_master(2_000_000_000), Some(2_000_000_000 + 100_000));
    }

    #[test]
    fn master_sync_bodies_drive_a_slave() {
        let mut master = MasterClock::new();
        let mut slave = SlaveClock::new();
        // The slave's local clock runs 50 ppm slow relative to the master.
        for k in 0..4u64 {
            let master_ns = k * 1_000_000_000;
            let local_ns = 5_000 + master_ns - master_ns / 20_000;
            let body = master.next_sync(master_ns);
            let (m, seq) = decode_sync_body(&body).expect("well-formed body");
            assert!(slave.on_sync(local_ns, m, seq));
        }
        assert_eq!(master.last_seq(), 4);
        let ppm = slave.drift_ppm().expect("drift estimated");
        assert!((ppm - 50).abs() <= 2, "estimated {ppm} ppm");
    }

    #[test]
    fn stale_or_duplicate_sync_is_ignored() {
        let mut c = SlaveClock::new();
        assert!(c.on_sync(0, 0, 5));
        assert!(!c.on_sync(10, 10, 5));
        assert!(!c.on_sync(10, 10, 4));
        assert!(c.on_sync(10, 10, 6));
    }
}
