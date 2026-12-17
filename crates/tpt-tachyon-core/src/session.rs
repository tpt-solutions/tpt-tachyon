// SPDX-License-Identifier: MIT OR Apache-2.0
//! Fast-path session contract (spec §22.3, decision D-06).
//!
//! Both sides exchange a [`FastPathContract`] before deterministic mode starts.
//! [`FastPathContract::negotiate`] yields the single agreed contract. After
//! that the fast path needs no dynamic interpretation.

use crate::cell::{CellSize, MAX_VC};
use crate::opcode::{all_mask, Opcode};
use crate::version::ProtocolVersion;

/// Maximum number of bonded lanes in v0.
pub const MAX_LANES: u8 = 8;

/// Security modes (spec §21.3).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SecurityMode {
    /// Lab only, no encryption and no authentication.
    Plain,
    /// Authenticated (control plane) but not encrypted.
    Auth,
    /// Inline hardware encryption. Not implemented in v0.
    Encrypted,
    /// Dedicated directional link plus encryption. Not implemented in v0.
    Isolated,
}

impl SecurityMode {
    /// Whether this mode is implemented in v0.
    #[must_use]
    pub const fn implemented_in_v0(self) -> bool {
        matches!(self, SecurityMode::Plain | SecurityMode::Auth)
    }
}

/// Reliability modes (spec §14).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum ReliabilityMode {
    /// Raw stream: no retry, minimal CRC.
    R0,
    /// Detect and drop: CRC required, no retransmission.
    R1,
    /// Bounded retry within a fixed window; deadline expiry reports an error.
    R2,
    /// Reliable ordered: retry and in-order delivery required.
    R3,
    /// Protected control: duplicated cells, strong CRC, strict sequencing.
    R4,
}

/// Clock roles (spec §15.3).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClockMode {
    /// Host-side adapter is the master clock.
    Master,
    /// Remote side follows master sync cells and estimates drift.
    Follower,
}

/// Device profiles (spec §9.4, §20).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Profile {
    /// High-throughput streams.
    Stream,
    /// Explicit memory movement.
    Dma,
    /// Compute offload.
    Accel,
    /// Block storage.
    Storage,
    /// Experimental memory extension.
    MemExt,
}

const CONTROL_OPS: u32 = bit(Opcode::Ping)
    | bit(Opcode::Train)
    | bit(Opcode::Credit)
    | bit(Opcode::Reset)
    | bit(Opcode::Error)
    | bit(Opcode::Sync);

const TXN_OPS: u32 = bit(Opcode::ReadReq)
    | bit(Opcode::ReadCpl)
    | bit(Opcode::WritePosted)
    | bit(Opcode::WriteNonPosted)
    | bit(Opcode::WriteCpl)
    | bit(Opcode::DmaDesc)
    | bit(Opcode::Fence)
    | bit(Opcode::Doorbell)
    | bit(Opcode::Interrupt);

const fn bit(op: Opcode) -> u32 {
    op.bit()
}

impl Profile {
    /// Opcodes a profile may enable.
    #[must_use]
    pub const fn allowed_opcodes(self) -> u32 {
        match self {
            Profile::Stream => CONTROL_OPS | bit(Opcode::Stream) | bit(Opcode::Fence),
            Profile::Dma | Profile::Storage | Profile::MemExt => CONTROL_OPS | TXN_OPS,
            Profile::Accel => CONTROL_OPS | TXN_OPS | bit(Opcode::Stream),
        }
    }
}

/// Default reliability per VC (spec §18). VCs 6..=15 default to R3 (safe).
pub const DEFAULT_VC_RELIABILITY: [ReliabilityMode; MAX_VC as usize] = [
    ReliabilityMode::R4, // 0 link control
    ReliabilityMode::R3, // 1 DMA control
    ReliabilityMode::R2, // 2 bulk tensor data
    ReliabilityMode::R1, // 3 video / stream
    ReliabilityMode::R0, // 4 telemetry
    ReliabilityMode::R3, // 5 storage traffic
    ReliabilityMode::R3,
    ReliabilityMode::R3,
    ReliabilityMode::R3,
    ReliabilityMode::R3,
    ReliabilityMode::R3,
    ReliabilityMode::R3,
    ReliabilityMode::R3,
    ReliabilityMode::R3,
    ReliabilityMode::R3,
    ReliabilityMode::R3,
];

/// The agreed parameters of a fast-path session.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FastPathContract {
    /// Protocol version (minor = negotiated minimum after negotiation).
    pub version: ProtocolVersion,
    /// Enabled opcodes as a bitmask over [`Opcode::ALL`].
    pub opcodes: u32,
    /// Cell sizes this side supports, as a [`CellSize::set_bit`] bitset.
    /// Negotiation picks the largest size in common.
    pub cell_size_set: u8,
    /// Selected cell size. Set by [`FastPathContract::negotiate`].
    pub cell_size: CellSize,
    /// Reliability per virtual channel.
    pub vc_reliability: [ReliabilityMode; MAX_VC as usize],
    /// Number of bonded lanes (1..=[`MAX_LANES`]).
    pub lane_count: u8,
    /// Per-lane rate in Mb/s.
    pub lane_rate_mbps: u32,
    /// Maximum retransmissions per cell in R2/R3.
    pub retry_limit: u8,
    /// Receiver reorder window in cells.
    pub reorder_window: u16,
    /// Data-plane security mode.
    pub security: SecurityMode,
    /// Clock role.
    pub clock: ClockMode,
    /// Device profile.
    pub profile: Profile,
}

/// Contract validation and negotiation failures.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ContractError {
    /// Security mode not implemented in v0.
    UnsupportedSecurityMode,
    /// Lane count is zero or above [`MAX_LANES`].
    InvalidLaneCount(u8),
    /// VC 0 (link control) must be R4.
    ControlVcNotProtected,
    /// Enabled opcodes include ones the profile does not allow, or unknown bits.
    OpcodeNotAllowed(u32),
    /// Control opcodes (PING, CREDIT, RESET, ERROR) must be enabled.
    MissingControlOpcodes,
    /// Reorder window must be at least 1 cell.
    ZeroReorderWindow,
    /// Peers have no protocol version in common.
    NoCommonVersion,
    /// Peers share no cell size.
    NoCommonCellSize,
    /// Peers disagree on a field that must match exactly.
    Mismatch(&'static str),
}

/// Length of the wire form of a [`FastPathContract`] (the selected cell size is not sent).
pub const CONTRACT_WIRE_LEN: usize = 33;

/// Whether a cell in `mode` must carry a payload CRC (spec §14, decision D-12).
/// R0 has minimal protection and the CRC is optional. R1R4 require it.
#[must_use]
pub const fn payload_crc_required(mode: ReliabilityMode) -> bool {
    !matches!(mode, ReliabilityMode::R0)
}

fn rel_to_wire(r: ReliabilityMode) -> u8 {
    match r {
        ReliabilityMode::R0 => 0,
        ReliabilityMode::R1 => 1,
        ReliabilityMode::R2 => 2,
        ReliabilityMode::R3 => 3,
        ReliabilityMode::R4 => 4,
    }
}

fn rel_from_wire(b: u8) -> Option<ReliabilityMode> {
    Some(match b {
        0 => ReliabilityMode::R0,
        1 => ReliabilityMode::R1,
        2 => ReliabilityMode::R2,
        3 => ReliabilityMode::R3,
        4 => ReliabilityMode::R4,
        _ => return None,
    })
}

impl FastPathContract {
    /// Checks internal consistency of a single side's contract.
    ///
    /// # Errors
    /// Returns the first [`ContractError`] found.
    pub fn validate(&self) -> Result<(), ContractError> {
        if !self.security.implemented_in_v0() {
            return Err(ContractError::UnsupportedSecurityMode);
        }
        if self.lane_count == 0 || self.lane_count > MAX_LANES {
            return Err(ContractError::InvalidLaneCount(self.lane_count));
        }
        if self.vc_reliability[0] != ReliabilityMode::R4 {
            return Err(ContractError::ControlVcNotProtected);
        }
        if self.reorder_window == 0 {
            return Err(ContractError::ZeroReorderWindow);
        }
        let extra = self.opcodes & !(self.profile.allowed_opcodes() & all_mask());
        if extra != 0 {
            return Err(ContractError::OpcodeNotAllowed(extra));
        }
        let required =
            bit(Opcode::Ping) | bit(Opcode::Credit) | bit(Opcode::Reset) | bit(Opcode::Error);
        if self.opcodes & required != required {
            return Err(ContractError::MissingControlOpcodes);
        }
        Ok(())
    }

    /// Serialises the proposal (without the selected cell size) into the
    /// fixed 33-byte wire form carried in a session-setup PING body.
    #[must_use]
    pub fn to_wire(&self) -> [u8; CONTRACT_WIRE_LEN] {
        let mut b = [0u8; CONTRACT_WIRE_LEN];
        b[0] = self.version.to_wire();
        b[1..5].copy_from_slice(&self.opcodes.to_le_bytes());
        b[5] = self.cell_size_set;
        b[6] = self.lane_count;
        b[7..11].copy_from_slice(&self.lane_rate_mbps.to_le_bytes());
        b[11] = self.retry_limit;
        b[12..14].copy_from_slice(&self.reorder_window.to_le_bytes());
        b[14] = match self.security {
            SecurityMode::Plain => 0,
            SecurityMode::Auth => 1,
            SecurityMode::Encrypted => 2,
            SecurityMode::Isolated => 3,
        };
        b[15] = match self.clock {
            ClockMode::Master => 0,
            ClockMode::Follower => 1,
        };
        b[16] = match self.profile {
            Profile::Stream => 0,
            Profile::Dma => 1,
            Profile::Accel => 2,
            Profile::Storage => 3,
            Profile::MemExt => 4,
        };
        for (i, r) in self.vc_reliability.iter().enumerate() {
            b[17 + i] = rel_to_wire(*r);
        }
        b
    }

    /// Parses the wire form. The selected cell size is set to the largest one
    /// offered; [`FastPathContract::negotiate`] replaces it with the agreed size.
    ///
    /// # Errors
    /// Returns [`ContractError::Mismatch`] naming the malformed field.
    pub fn from_wire(b: &[u8]) -> Result<Self, ContractError> {
        if b.len() != CONTRACT_WIRE_LEN {
            return Err(ContractError::Mismatch("contract length"));
        }
        let mut op = [0u8; 4];
        op.copy_from_slice(&b[1..5]);
        let mut rate = [0u8; 4];
        rate.copy_from_slice(&b[7..11]);
        let mut win = [0u8; 2];
        win.copy_from_slice(&b[12..14]);
        let security = match b[14] {
            0 => SecurityMode::Plain,
            1 => SecurityMode::Auth,
            2 => SecurityMode::Encrypted,
            3 => SecurityMode::Isolated,
            _ => return Err(ContractError::Mismatch("security")),
        };
        let clock = match b[15] {
            0 => ClockMode::Master,
            1 => ClockMode::Follower,
            _ => return Err(ContractError::Mismatch("clock")),
        };
        let profile = match b[16] {
            0 => Profile::Stream,
            1 => Profile::Dma,
            2 => Profile::Accel,
            3 => Profile::Storage,
            4 => Profile::MemExt,
            _ => return Err(ContractError::Mismatch("profile")),
        };
        let mut vc_reliability = [ReliabilityMode::R3; MAX_VC as usize];
        for (i, slot) in vc_reliability.iter_mut().enumerate() {
            *slot = rel_from_wire(b[17 + i]).ok_or(ContractError::Mismatch("vc_reliability"))?;
        }
        let cell_size_set = b[5];
        let cell_size = CellSize::ALL
            .iter()
            .rev()
            .copied()
            .find(|s| cell_size_set & s.set_bit() != 0)
            .unwrap_or(CellSize::B64);
        Ok(Self {
            version: ProtocolVersion::from_wire(b[0]),
            opcodes: u32::from_le_bytes(op),
            cell_size_set,
            cell_size,
            vc_reliability,
            lane_count: b[6],
            lane_rate_mbps: u32::from_le_bytes(rate),
            retry_limit: b[11],
            reorder_window: u16::from_le_bytes(win),
            security,
            clock,
            profile,
        })
    }

    /// Negotiates a single agreed contract from two proposals.
    ///
    /// Rules: versions must share a major and take the lower minor; opcodes
    /// are intersected; the largest common cell size is selected; reliability
    /// per VC, security mode, clock mode and profile must match exactly; lane
    /// count, lane rate, retry limit and reorder window take the minimum.
    ///
    /// # Errors
    /// Returns a [`ContractError`] if either side is invalid or they disagree.
    pub fn negotiate(local: &Self, peer: &Self) -> Result<Self, ContractError> {
        local.validate()?;
        peer.validate()?;
        let version = local
            .version
            .negotiate(peer.version)
            .map_err(|_| ContractError::NoCommonVersion)?;
        if local.profile != peer.profile {
            return Err(ContractError::Mismatch("profile"));
        }
        if local.security != peer.security {
            return Err(ContractError::Mismatch("security"));
        }
        if local.clock == peer.clock {
            return Err(ContractError::Mismatch("clock roles must differ"));
        }
        if local.vc_reliability != peer.vc_reliability {
            return Err(ContractError::Mismatch("vc_reliability"));
        }
        let common_sizes = local.cell_size_set & peer.cell_size_set;
        let cell_size = CellSize::ALL
            .iter()
            .rev()
            .copied()
            .find(|s| common_sizes & s.set_bit() != 0)
            .ok_or(ContractError::NoCommonCellSize)?;
        let out = Self {
            version,
            opcodes: local.opcodes & peer.opcodes,
            cell_size_set: common_sizes,
            cell_size,
            vc_reliability: local.vc_reliability,
            lane_count: local.lane_count.min(peer.lane_count),
            lane_rate_mbps: local.lane_rate_mbps.min(peer.lane_rate_mbps),
            retry_limit: local.retry_limit.min(peer.retry_limit),
            reorder_window: local.reorder_window.min(peer.reorder_window),
            security: local.security,
            clock: local.clock,
            profile: local.profile,
        };
        out.validate()?;
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn base(clock: ClockMode) -> FastPathContract {
        FastPathContract {
            version: ProtocolVersion::CURRENT,
            opcodes: CONTROL_OPS | TXN_OPS,
            cell_size_set: CellSize::B64.set_bit() | CellSize::B256.set_bit(),
            cell_size: CellSize::B64,
            vc_reliability: DEFAULT_VC_RELIABILITY,
            lane_count: 4,
            lane_rate_mbps: 25_000,
            retry_limit: 4,
            reorder_window: 64,
            security: SecurityMode::Plain,
            clock,
            profile: Profile::Dma,
        }
    }

    #[test]
    fn negotiation_selects_largest_common_size_and_min_params() {
        let host = base(ClockMode::Master);
        let mut dev = base(ClockMode::Follower);
        dev.cell_size_set = CellSize::B64.set_bit() | CellSize::B128.set_bit();
        dev.lane_count = 2;
        dev.retry_limit = 2;
        let agreed = FastPathContract::negotiate(&host, &dev).unwrap();
        assert_eq!(agreed.cell_size, CellSize::B64);
        assert_eq!(agreed.lane_count, 2);
        assert_eq!(agreed.retry_limit, 2);
    }

    #[test]
    fn negotiation_rejects_mismatches() {
        let host = base(ClockMode::Master);
        let mut dev = base(ClockMode::Follower);
        dev.profile = Profile::Stream;
        dev.opcodes = CONTROL_OPS | bit(Opcode::Stream);
        assert_eq!(
            FastPathContract::negotiate(&host, &dev),
            Err(ContractError::Mismatch("profile"))
        );

        let dev = base(ClockMode::Master);
        assert!(FastPathContract::negotiate(&host, &dev).is_err());
    }

    #[test]
    fn wire_form_roundtrips() {
        let c = base(ClockMode::Follower);
        let back = FastPathContract::from_wire(&c.to_wire()).unwrap();
        assert_eq!(back.opcodes, c.opcodes);
        assert_eq!(back.vc_reliability, c.vc_reliability);
        assert_eq!(back.lane_count, c.lane_count);
        assert_eq!(back.clock, ClockMode::Follower);
        assert!(FastPathContract::from_wire(&[0u8; 5]).is_err());
    }

    #[test]
    fn payload_crc_rule_per_mode() {
        assert!(!payload_crc_required(ReliabilityMode::R0));
        assert!(payload_crc_required(ReliabilityMode::R1));
        assert!(payload_crc_required(ReliabilityMode::R4));
    }

    #[test]
    fn validation_catches_policy_violations() {
        let mut c = base(ClockMode::Master);
        c.security = SecurityMode::Encrypted;
        assert_eq!(c.validate(), Err(ContractError::UnsupportedSecurityMode));

        let mut c = base(ClockMode::Master);
        c.vc_reliability[0] = ReliabilityMode::R3;
        assert_eq!(c.validate(), Err(ContractError::ControlVcNotProtected));

        let mut c = base(ClockMode::Master);
        c.profile = Profile::Stream;
        assert!(matches!(
            c.validate(),
            Err(ContractError::OpcodeNotAllowed(_))
        ));

        let mut c = base(ClockMode::Master);
        c.lane_count = 0;
        assert_eq!(c.validate(), Err(ContractError::InvalidLaneCount(0)));
    }
}
