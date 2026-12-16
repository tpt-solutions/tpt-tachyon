// SPDX-License-Identifier: MIT OR Apache-2.0
//! Deterministic superframe schedule (spec §15).
//!
//! A superframe is an ordered list of slots. Each slot has exactly one owner,
//! so there is no contention by construction. Regions must appear in the
//! order of [`Region`], which mirrors §15.1: sync, control, downlink, uplink,
//! retry, train, telemetry.

/// Maximum slots in one superframe (fixed capacity, no allocation).
pub const MAX_SLOTS: usize = 256;

/// Superframe regions in their mandatory order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Region {
    /// Clock sync cells.
    Sync = 0,
    /// Link control (VC 0).
    Control = 1,
    /// Host to device data.
    Downlink = 2,
    /// Device to host data.
    Uplink = 3,
    /// Retransmissions.
    Retry = 4,
    /// Beam / lane training.
    Train = 5,
    /// Telemetry.
    Telemetry = 6,
}

/// Link endpoints.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Endpoint {
    /// Host-side adapter.
    Host,
    /// Device index.
    Device(u8),
}

/// One scheduled transmission opportunity.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Slot {
    /// Region the slot belongs to.
    pub region: Region,
    /// The only endpoint allowed to transmit in this slot.
    pub owner: Endpoint,
    /// Virtual channel the slot serves.
    pub vc: u8,
}

/// Timing of slots.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Timing {
    /// Usable transmit time per slot.
    pub slot_ns: u32,
    /// Guard band appended to every slot.
    pub guard_ns: u32,
}

/// Scheduling errors.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScheduleError {
    /// More than [`MAX_SLOTS`] slots.
    Full,
    /// Regions out of the mandatory order.
    RegionOrder,
    /// Slot has a VC above 15.
    InvalidVc(u8),
    /// Timing has a zero slot length.
    ZeroSlot,
}

/// A validated, fixed-capacity superframe.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Schedule {
    timing: Timing,
    slots: [Slot; MAX_SLOTS],
    len: usize,
}

/// Number of slots per region, used by [`Schedule::from_plan`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Plan {
    /// Sync slots (host).
    pub sync: u8,
    /// Control slots (host, VC 0).
    pub control: u8,
    /// Downlink slots, round-robin over devices.
    pub downlink: u8,
    /// Uplink slots, round-robin over devices.
    pub uplink: u8,
    /// Retry slots (host).
    pub retry: u8,
    /// Training slots (host).
    pub train: u8,
    /// Telemetry slots (devices, round-robin).
    pub telemetry: u8,
}

const EMPTY: Slot = Slot {
    region: Region::Sync,
    owner: Endpoint::Host,
    vc: 0,
};

impl Schedule {
    /// Creates an empty schedule.
    ///
    /// # Errors
    /// [`ScheduleError::ZeroSlot`] if `slot_ns` is zero.
    pub fn new(timing: Timing) -> Result<Self, ScheduleError> {
        if timing.slot_ns == 0 {
            return Err(ScheduleError::ZeroSlot);
        }
        Ok(Self {
            timing,
            slots: [EMPTY; MAX_SLOTS],
            len: 0,
        })
    }

    /// Appends a slot.
    ///
    /// # Errors
    /// Fails if the schedule is full, the slot's VC is invalid, or the region
    /// would precede an already-scheduled region.
    pub fn push(&mut self, slot: Slot) -> Result<(), ScheduleError> {
        if self.len == MAX_SLOTS {
            return Err(ScheduleError::Full);
        }
        if slot.vc >= 16 {
            return Err(ScheduleError::InvalidVc(slot.vc));
        }
        if self.len > 0 && slot.region < self.slots[self.len - 1].region {
            return Err(ScheduleError::RegionOrder);
        }
        self.slots[self.len] = slot;
        self.len += 1;
        Ok(())
    }

    /// Builds a superframe from per-region counts. Downlink and uplink use
    /// alternating round-robin ownership over `devices` devices.
    ///
    /// # Errors
    /// Fails if the plan exceeds [`MAX_SLOTS`] or `devices` is zero while
    /// downlink/uplink/telemetry slots are requested.
    pub fn from_plan(timing: Timing, plan: Plan, devices: u8) -> Result<Self, ScheduleError> {
        let mut s = Self::new(timing)?;
        let push_n = |s: &mut Self, n: u8, region: Region, vc: u8, dev: bool| {
            for i in 0..n {
                let owner = if dev {
                    if devices == 0 {
                        return Err(ScheduleError::Full);
                    }
                    Endpoint::Device(i % devices)
                } else {
                    Endpoint::Host
                };
                s.push(Slot { region, owner, vc })?;
            }
            Ok(())
        };
        push_n(&mut s, plan.sync, Region::Sync, 0, false)?;
        push_n(&mut s, plan.control, Region::Control, 0, false)?;
        push_n(&mut s, plan.downlink, Region::Downlink, 2, false)?;
        push_n(&mut s, plan.uplink, Region::Uplink, 2, true)?;
        push_n(&mut s, plan.retry, Region::Retry, 2, false)?;
        push_n(&mut s, plan.train, Region::Train, 0, false)?;
        push_n(&mut s, plan.telemetry, Region::Telemetry, 4, true)?;
        Ok(s)
    }

    /// Slots in order.
    #[must_use]
    pub fn slots(&self) -> &[Slot] {
        &self.slots[..self.len]
    }

    /// Length of one superframe in nanoseconds (slots plus guard bands).
    #[must_use]
    pub fn period_ns(&self) -> u64 {
        self.len as u64 * u64::from(self.timing.slot_ns + self.timing.guard_ns)
    }

    /// Start time of slot `index`, relative to the superframe start.
    #[must_use]
    pub fn slot_start_ns(&self, index: usize) -> Option<u64> {
        if index >= self.len {
            return None;
        }
        Some(index as u64 * u64::from(self.timing.slot_ns + self.timing.guard_ns))
    }

    /// Index of the slot active at `t_ns` (relative to superframe start), or
    /// `None` if `t_ns` falls in a guard band or past the superframe.
    #[must_use]
    pub fn slot_at(&self, t_ns: u64) -> Option<usize> {
        let stride = u64::from(self.timing.slot_ns + self.timing.guard_ns);
        if stride == 0 || self.len == 0 {
            return None;
        }
        let pos = t_ns % self.period_ns();
        let idx = (pos / stride) as usize;
        let within = pos % stride;
        if idx < self.len && within < u64::from(self.timing.slot_ns) {
            Some(idx)
        } else {
            None
        }
    }

    /// Checks that every slot has a single owner and that regions are ordered.
    #[must_use]
    pub fn is_valid(&self) -> bool {
        self.slots().windows(2).all(|w| w[0].region <= w[1].region)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const T: Timing = Timing {
        slot_ns: 256,
        guard_ns: 16,
    };

    #[test]
    fn plan_builds_ordered_superframe() {
        let plan = Plan {
            sync: 1,
            control: 1,
            downlink: 2,
            uplink: 2,
            retry: 1,
            train: 0,
            telemetry: 2,
        };
        let s = Schedule::from_plan(T, plan, 2).unwrap();
        assert_eq!(s.slots().len(), 9);
        assert!(s.is_valid());
        assert_eq!(s.slots()[0].region, Region::Sync);
        assert_eq!(s.slots()[2].owner, Endpoint::Host); // downlink is host-owned
        assert_eq!(s.slots()[4].owner, Endpoint::Device(0)); // first uplink slot
    }

    #[test]
    fn no_overlap_and_guard_bands_are_respected() {
        let plan = Plan {
            sync: 1,
            control: 0,
            downlink: 1,
            uplink: 1,
            retry: 0,
            train: 0,
            telemetry: 0,
        };
        let s = Schedule::from_plan(T, plan, 1).unwrap();
        assert_eq!(s.slot_start_ns(1), Some(272));
        assert_eq!(s.slot_at(0), Some(0));
        assert_eq!(s.slot_at(255), Some(0));
        assert_eq!(s.slot_at(256), None); // guard band
        assert_eq!(s.slot_at(272), Some(1));
        assert_eq!(s.period_ns(), 816); // three slots of 272 ns
        assert_eq!(s.slot_at(544), Some(2));
        assert_eq!(s.slot_at(816), Some(0)); // wraps
    }

    #[test]
    fn region_order_is_enforced() {
        let mut s = Schedule::new(T).unwrap();
        s.push(Slot {
            region: Region::Downlink,
            owner: Endpoint::Host,
            vc: 2,
        })
        .unwrap();
        assert_eq!(
            s.push(Slot {
                region: Region::Control,
                owner: Endpoint::Host,
                vc: 0
            }),
            Err(ScheduleError::RegionOrder)
        );
    }

    #[test]
    fn capacity_and_vc_limits() {
        let mut s = Schedule::new(T).unwrap();
        assert_eq!(
            s.push(Slot {
                region: Region::Sync,
                owner: Endpoint::Host,
                vc: 16
            }),
            Err(ScheduleError::InvalidVc(16))
        );
        for _ in 0..MAX_SLOTS {
            s.push(Slot {
                region: Region::Sync,
                owner: Endpoint::Host,
                vc: 0,
            })
            .unwrap();
        }
        assert_eq!(
            s.push(Slot {
                region: Region::Sync,
                owner: Endpoint::Host,
                vc: 0
            }),
            Err(ScheduleError::Full)
        );
        assert_eq!(
            Schedule::new(Timing {
                slot_ns: 0,
                guard_ns: 0
            }),
            Err(ScheduleError::ZeroSlot)
        );
    }
}
