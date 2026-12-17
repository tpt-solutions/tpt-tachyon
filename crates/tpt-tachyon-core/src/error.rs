// SPDX-License-Identifier: MIT OR Apache-2.0
//! Error type for cell encode/decode and session negotiation.

/// Errors raised while building, parsing or validating Tachyon data.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    /// Output or input buffer is smaller than the cell size requires.
    BufferTooSmall {
        /// Bytes required.
        needed: usize,
        /// Bytes available.
        have: usize,
    },
    /// Buffer length is not one of the negotiable cell sizes (64/128/256/512).
    InvalidCellSize(usize),
    /// Header-length field is not the fixed v0 header length (40).
    HeaderLenMismatch(u16),
    /// Version byte is not accepted by this implementation.
    VersionUnsupported(u8),
    /// A reserved field or byte was non-zero.
    ReservedNonZero(&'static str),
    /// Header CRC does not match the header bytes.
    HeaderCrcMismatch {
        /// CRC computed over the received header.
        expected: u32,
        /// CRC stored in the cell.
        found: u32,
    },
    /// Payload CRC does not match the payload bytes.
    PayloadCrcMismatch {
        /// CRC computed over the received payload.
        expected: u32,
        /// CRC stored in the cell.
        found: u32,
    },
    /// Cell-type byte is not a known cell type.
    InvalidCellType(u8),
    /// Opcode is not defined in v0 and not reserved for later use.
    UnknownOpcode(u16),
    /// Opcode is reserved for a later protocol version and invalid in v0.
    ReservedOpcode(u16),
    /// Opcode is valid, but not for the cell type it arrived in.
    OpcodeCellTypeMismatch {
        /// Opcode wire value.
        opcode: u16,
        /// Cell-type wire value.
        cell_type: u8,
    },
    /// Payload length exceeds the maximum for this cell size and flags.
    PayloadTooLarge {
        /// Requested payload length.
        len: usize,
        /// Maximum permitted payload length.
        max: usize,
    },
    /// Virtual channel number is outside the addressable range.
    InvalidVc(u16),
    /// Flag bits that are reserved in v0 are set.
    ReservedFlags(u32),
    /// Bytes between the payload and the trailer are not zero.
    NonZeroPadding,
    /// A payload field in a control or transaction body is malformed.
    MalformedBody(&'static str),
}

impl Error {
    /// Maps the error to the 16-bit wire code carried by an `ERROR` cell.
    #[must_use]
    pub const fn wire_code(&self) -> u16 {
        match self {
            Error::BufferTooSmall { .. } | Error::InvalidCellSize(_) => WireCode::BadSize as u16,
            Error::HeaderLenMismatch(_)
            | Error::ReservedNonZero(_)
            | Error::ReservedFlags(_)
            | Error::NonZeroPadding
            | Error::InvalidVc(_)
            | Error::PayloadTooLarge { .. }
            | Error::InvalidCellType(_)
            | Error::OpcodeCellTypeMismatch { .. }
            | Error::MalformedBody(_) => WireCode::Malformed as u16,
            Error::VersionUnsupported(_) => WireCode::Version as u16,
            Error::HeaderCrcMismatch { .. } => WireCode::HeaderCrc as u16,
            Error::PayloadCrcMismatch { .. } => WireCode::PayloadCrc as u16,
            Error::UnknownOpcode(_) | Error::ReservedOpcode(_) => WireCode::BadOpcode as u16,
        }
    }
}

/// Wire error codes carried in the payload of an `ERROR` cell.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u16)]
pub enum WireCode {
    /// Cell or buffer size is not supported.
    BadSize = 0x0001,
    /// Cell is structurally malformed.
    Malformed = 0x0002,
    /// Protocol version is not supported.
    Version = 0x0003,
    /// Header CRC failed.
    HeaderCrc = 0x0004,
    /// Payload CRC failed.
    PayloadCrc = 0x0005,
    /// Opcode unknown or not valid in v0.
    BadOpcode = 0x0006,
    /// Transaction did not complete before its deadline.
    Timeout = 0x0010,
    /// Retry budget exhausted before delivery.
    RetryExhausted = 0x0011,
    /// Virtual channel has no credits.
    NoCredit = 0x0012,
    /// Reorder window exceeded.
    ReorderOverflow = 0x0013,
    /// Ordering fence violated.
    FenceViolation = 0x0014,
}

#[cfg(test)]
mod tests {
    use super::{Error, WireCode};

    #[test]
    fn every_error_maps_to_its_wire_family() {
        let cases: [(Error, WireCode); 12] = [
            (
                Error::BufferTooSmall { needed: 2, have: 1 },
                WireCode::BadSize,
            ),
            (Error::InvalidCellSize(100), WireCode::BadSize),
            (Error::VersionUnsupported(9), WireCode::Version),
            (Error::NonZeroPadding, WireCode::Malformed),
            (Error::InvalidVc(99), WireCode::Malformed),
            (Error::MalformedBody("x"), WireCode::Malformed),
            (Error::ReservedOpcode(0x0100), WireCode::BadOpcode),
            (
                Error::PayloadCrcMismatch {
                    expected: 1,
                    found: 2,
                },
                WireCode::PayloadCrc,
            ),
            (Error::ReservedFlags(0x8000), WireCode::Malformed),
            (Error::InvalidCellType(7), WireCode::Malformed),
            (
                Error::PayloadTooLarge { len: 9, max: 8 },
                WireCode::Malformed,
            ),
            (Error::ReservedNonZero("pad"), WireCode::Malformed),
        ];
        for (err, want) in cases {
            assert_eq!(err.wire_code(), want as u16, "{err:?}");
        }
    }

    #[test]
    fn wire_codes_are_stable() {
        assert_eq!(
            Error::HeaderCrcMismatch {
                expected: 0,
                found: 1
            }
            .wire_code(),
            0x0004
        );
        assert_eq!(
            Error::UnknownOpcode(0xFFFF).wire_code(),
            WireCode::BadOpcode as u16
        );
    }
}
