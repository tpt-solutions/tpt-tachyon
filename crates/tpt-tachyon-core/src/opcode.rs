// SPDX-License-Identifier: MIT OR Apache-2.0
//! Opcodes and the opcode validity table (spec §13, decision D-04).

use crate::error::Error;

/// Cell type byte. Each opcode is valid for exactly one cell type.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum CellType {
    /// Link-level control: liveness, training, credits, reset, errors.
    Control = 0,
    /// Transaction-layer traffic: reads, writes, DMA, fences, doorbells.
    Transaction = 1,
    /// Bulk data carried by a stream profile.
    Data = 2,
}

impl CellType {
    /// Decodes the wire byte.
    ///
    /// # Errors
    /// Returns [`Error::InvalidCellType`] for unknown values.
    pub fn from_wire(byte: u8) -> Result<Self, Error> {
        match byte {
            0 => Ok(CellType::Control),
            1 => Ok(CellType::Transaction),
            2 => Ok(CellType::Data),
            other => Err(Error::InvalidCellType(other)),
        }
    }
}

/// Opcodes defined in protocol v0.1.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u16)]
pub enum Opcode {
    /// Link liveness probe.
    Ping = 0x0001,
    /// Beam / lane training.
    Train = 0x0002,
    /// Credit (flow-control) update.
    Credit = 0x0003,
    /// Read request.
    ReadReq = 0x0010,
    /// Read completion.
    ReadCpl = 0x0011,
    /// Write without completion.
    WritePosted = 0x0020,
    /// Write requiring completion.
    WriteNonPosted = 0x0021,
    /// Write completion.
    WriteCpl = 0x0022,
    /// DMA descriptor.
    DmaDesc = 0x0030,
    /// Stream payload.
    Stream = 0x0040,
    /// Ordering barrier.
    Fence = 0x0050,
    /// Notify remote device.
    Doorbell = 0x0060,
    /// Signal host or device event.
    Interrupt = 0x0061,
    /// Reset channel or device.
    Reset = 0x0070,
    /// Error notification.
    Error = 0x0080,
    /// Time-sync reading from the master clock. Body: `master_ns u64 LE`,
    /// `seq u32 LE` (see `tpt-tachyon-link::clock`). Added in v0.1 as decision D-15.
    Sync = 0x0004,
}

/// Opcode values reserved for later versions. Invalid in v0.
pub const RESERVED_LATER: [(u16, &str); 5] = [
    (0x0100, "ATOMIC_CAS"),
    (0x0101, "ATOMIC_ADD"),
    (0x0110, "PREFETCH"),
    (0x0111, "CACHE_HINT"),
    (0x0120, "MEM_PAGE_REQ"),
];

impl Opcode {
    /// Every v0 opcode, in index order (index is the bit position in a
    /// session's enabled-opcode mask).
    pub const ALL: [Opcode; 16] = [
        Opcode::Ping,
        Opcode::Train,
        Opcode::Credit,
        Opcode::ReadReq,
        Opcode::ReadCpl,
        Opcode::WritePosted,
        Opcode::WriteNonPosted,
        Opcode::WriteCpl,
        Opcode::DmaDesc,
        Opcode::Stream,
        Opcode::Fence,
        Opcode::Doorbell,
        Opcode::Interrupt,
        Opcode::Reset,
        Opcode::Error,
        Opcode::Sync,
    ];

    /// Decodes a wire opcode.
    ///
    /// # Errors
    /// [`Error::ReservedOpcode`] for later-version opcodes, otherwise
    /// [`Error::UnknownOpcode`].
    pub fn from_wire(value: u16) -> Result<Self, Error> {
        for op in Self::ALL {
            if op as u16 == value {
                return Ok(op);
            }
        }
        if RESERVED_LATER.iter().any(|(v, _)| *v == value) {
            return Err(Error::ReservedOpcode(value));
        }
        Err(Error::UnknownOpcode(value))
    }

    /// The cell type this opcode must travel in.
    #[must_use]
    pub const fn cell_type(self) -> CellType {
        match self {
            Opcode::Ping
            | Opcode::Train
            | Opcode::Credit
            | Opcode::Reset
            | Opcode::Error
            | Opcode::Sync => CellType::Control,
            Opcode::Stream => CellType::Data,
            _ => CellType::Transaction,
        }
    }

    /// Bit position of this opcode in a session's enabled-opcode mask.
    #[must_use]
    pub const fn index(self) -> u8 {
        let mut i = 0;
        while i < Self::ALL.len() {
            if Self::ALL[i] as u16 == self as u16 {
                return i as u8;
            }
            i += 1;
        }
        // Unreachable: every variant is listed in ALL (checked by tests).
        0
    }

    /// Mask bit for this opcode.
    #[must_use]
    pub const fn bit(self) -> u32 {
        1u32 << self.index()
    }
}

/// Returns the mask of all v0 opcodes.
#[must_use]
pub const fn all_mask() -> u32 {
    let mut mask = 0u32;
    let mut i = 0;
    while i < Opcode::ALL.len() {
        mask |= 1u32 << i;
        i += 1;
    }
    mask
}

#[cfg(test)]
mod tests {
    use super::{all_mask, CellType, Opcode, RESERVED_LATER};
    use crate::error::Error;

    #[test]
    fn every_opcode_roundtrips_and_is_indexed() {
        for (i, op) in Opcode::ALL.iter().enumerate() {
            assert_eq!(Opcode::from_wire(*op as u16), Ok(*op));
            assert_eq!(op.index() as usize, i);
        }
        assert_eq!(all_mask().count_ones(), 16);
        assert_eq!(Opcode::from_wire(0x0004), Ok(Opcode::Sync));
        assert_eq!(Opcode::Sync.cell_type(), CellType::Control);
    }

    #[test]
    fn reserved_opcodes_are_rejected_distinctly() {
        for (v, _) in RESERVED_LATER {
            assert_eq!(Opcode::from_wire(v), Err(Error::ReservedOpcode(v)));
        }
        assert_eq!(Opcode::from_wire(0x7777), Err(Error::UnknownOpcode(0x7777)));
    }

    #[test]
    fn cell_type_table() {
        assert_eq!(Opcode::Ping.cell_type(), CellType::Control);
        assert_eq!(Opcode::ReadReq.cell_type(), CellType::Transaction);
        assert_eq!(Opcode::Stream.cell_type(), CellType::Data);
    }
}
