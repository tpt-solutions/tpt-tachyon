// SPDX-License-Identifier: MIT OR Apache-2.0
//! Fixed-size cell format (spec §12, decision D-01).
//!
//! Byte-exact layout, little-endian, 40-byte header, no implicit padding:
//!
//! | offset | size | field                                            |
//! |-------:|-----:|--------------------------------------------------|
//! |      0 |    1 | version (major<<4 \| minor)                       |
//! |      1 |    1 | cell_type                                        |
//! |      2 |    2 | opcode                                           |
//! |      4 |    2 | header_len (always 40)                           |
//! |      6 |    2 | payload_len                                      |
//! |      8 |    2 | virtual_channel (0..=15)                         |
//! |     10 |    1 | key_epoch (reserved for security; carried only)  |
//! |     11 |    1 | reserved (must be 0)                             |
//! |     12 |    4 | sequence                                         |
//! |     16 |    8 | transaction_id                                   |
//! |     24 |    8 | address_or_tag                                   |
//! |     32 |    4 | flags                                            |
//! |     36 |    4 | header_crc (CRC-32 over bytes 0..36)             |
//!
//! Payload starts at offset 40. If [`flags::PAYLOAD_CRC`] is set, the last
//! 4 bytes of the cell hold a CRC-32 of the payload, and the maximum payload
//! shrinks by 4. Bytes between the payload and the trailer must be zero.

use crate::crc::crc32;
use crate::error::Error;
use crate::opcode::{CellType, Opcode};
use crate::version::ProtocolVersion;

/// Fixed v0 header length in bytes.
pub const HEADER_LEN: usize = 40;
/// Value of the header_len field.
pub const HEADER_LEN_FIELD: u16 = HEADER_LEN as u16;
/// Number of addressable virtual channels (VC 0..=15; 0..=5 have defaults).
pub const MAX_VC: u16 = 16;
/// Size of a CRC field in bytes.
pub const CRC_LEN: usize = 4;

/// Flag bits. Bits not listed here are reserved and must be zero in v0.
pub mod flags {
    /// Payload CRC-32 trailer is present in the last 4 bytes of the cell.
    pub const PAYLOAD_CRC: u32 = 1 << 0;
    /// Last cell of a multi-cell transaction.
    pub const LAST_IN_TXN: u32 = 1 << 1;
    /// Transaction is posted (no completion expected).
    pub const POSTED: u32 = 1 << 2;
    /// Cell is a duplicate copy sent for control-cell duplication (R4).
    pub const DUPLICATE: u32 = 1 << 3;
    /// Mask of reserved flag bits (bits 4..=31).
    pub const RESERVED_MASK: u32 = !0x0F;
}

/// Negotiable cell sizes (spec §12, decision D-05).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[repr(u16)]
pub enum CellSize {
    /// 64-byte cell.
    B64 = 64,
    /// 128-byte cell.
    B128 = 128,
    /// 256-byte cell.
    B256 = 256,
    /// 512-byte cell.
    B512 = 512,
}

impl CellSize {
    /// All sizes, smallest first.
    pub const ALL: [CellSize; 4] = [
        CellSize::B64,
        CellSize::B128,
        CellSize::B256,
        CellSize::B512,
    ];

    /// Size in bytes.
    #[must_use]
    pub const fn bytes(self) -> usize {
        self as usize
    }

    /// Parses an exact cell length.
    ///
    /// # Errors
    /// [`Error::InvalidCellSize`] if `len` is not 64, 128, 256 or 512.
    pub fn from_len(len: usize) -> Result<Self, Error> {
        match len {
            64 => Ok(CellSize::B64),
            128 => Ok(CellSize::B128),
            256 => Ok(CellSize::B256),
            512 => Ok(CellSize::B512),
            other => Err(Error::InvalidCellSize(other)),
        }
    }

    /// Bit for this size in a negotiation set (bit 0 = 64 B … bit 3 = 512 B).
    #[must_use]
    pub const fn set_bit(self) -> u8 {
        match self {
            CellSize::B64 => 1,
            CellSize::B128 => 2,
            CellSize::B256 => 4,
            CellSize::B512 => 8,
        }
    }

    /// Maximum payload for this size under the given flags.
    #[must_use]
    pub const fn max_payload(self, flags: u32) -> usize {
        let trailer = if flags & flags::PAYLOAD_CRC != 0 {
            CRC_LEN
        } else {
            0
        };
        self.bytes() - HEADER_LEN - trailer
    }
}

/// Decoded (or to-be-encoded) cell header.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Header {
    /// Protocol version.
    pub version: ProtocolVersion,
    /// Cell type; must match `opcode.cell_type()`.
    pub cell_type: CellType,
    /// Opcode.
    pub opcode: Opcode,
    /// Payload length in bytes.
    pub payload_len: u16,
    /// Virtual channel, 0..=15.
    pub vc: u16,
    /// Key epoch for security modes (zero in plain mode).
    pub key_epoch: u8,
    /// Per-VC sequence number.
    pub sequence: u32,
    /// Transaction identifier.
    pub transaction_id: u64,
    /// Address for memory operations, or tag for completions.
    pub address_or_tag: u64,
    /// Flag bits (see [`flags`]).
    pub flags: u32,
}

impl Header {
    /// Builds a header whose cell type is derived from the opcode.
    #[must_use]
    pub fn new(opcode: Opcode, vc: u16, sequence: u32, payload_len: u16) -> Self {
        Self {
            version: ProtocolVersion::CURRENT,
            cell_type: opcode.cell_type(),
            opcode,
            payload_len,
            vc,
            key_epoch: 0,
            sequence,
            transaction_id: 0,
            address_or_tag: 0,
            flags: 0,
        }
    }
}

fn check_header_semantics(h: &Header) -> Result<(), Error> {
    if h.opcode.cell_type() != h.cell_type {
        return Err(Error::OpcodeCellTypeMismatch {
            opcode: h.opcode as u16,
            cell_type: h.cell_type as u8,
        });
    }
    if h.vc >= MAX_VC {
        return Err(Error::InvalidVc(h.vc));
    }
    if h.flags & flags::RESERVED_MASK != 0 {
        return Err(Error::ReservedFlags(h.flags));
    }
    Ok(())
}

/// Encodes `header` and `payload` into `out` as one cell of `size` bytes.
///
/// `out` must be at least `size` bytes; bytes `0..size` are fully written.
/// Returns the number of bytes written (always `size.bytes()`).
///
/// # Errors
/// Returns an error if `out` is too small, the header is inconsistent with
/// `payload`, or the payload exceeds [`CellSize::max_payload`].
pub fn encode(
    header: &Header,
    payload: &[u8],
    size: CellSize,
    out: &mut [u8],
) -> Result<usize, Error> {
    let n = size.bytes();
    if out.len() < n {
        return Err(Error::BufferTooSmall {
            needed: n,
            have: out.len(),
        });
    }
    check_header_semantics(header)?;
    if payload.len() != usize::from(header.payload_len) {
        return Err(Error::MalformedBody("payload_len does not match payload"));
    }
    let max = size.max_payload(header.flags);
    if payload.len() > max {
        return Err(Error::PayloadTooLarge {
            len: payload.len(),
            max,
        });
    }

    let cell = &mut out[..n];
    cell.fill(0);
    cell[0] = header.version.to_wire();
    cell[1] = header.cell_type as u8;
    cell[2..4].copy_from_slice(&(header.opcode as u16).to_le_bytes());
    cell[4..6].copy_from_slice(&HEADER_LEN_FIELD.to_le_bytes());
    cell[6..8].copy_from_slice(&header.payload_len.to_le_bytes());
    cell[8..10].copy_from_slice(&header.vc.to_le_bytes());
    cell[10] = header.key_epoch;
    cell[12..16].copy_from_slice(&header.sequence.to_le_bytes());
    cell[16..24].copy_from_slice(&header.transaction_id.to_le_bytes());
    cell[24..32].copy_from_slice(&header.address_or_tag.to_le_bytes());
    cell[32..36].copy_from_slice(&header.flags.to_le_bytes());
    let hcrc = crc32(&cell[..36]);
    cell[36..40].copy_from_slice(&hcrc.to_le_bytes());

    cell[HEADER_LEN..HEADER_LEN + payload.len()].copy_from_slice(payload);
    if header.flags & flags::PAYLOAD_CRC != 0 {
        let pcrc = crc32(payload);
        cell[n - CRC_LEN..].copy_from_slice(&pcrc.to_le_bytes());
    }
    Ok(n)
}

fn read_u16(b: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([b[at], b[at + 1]])
}

fn read_u32(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]])
}

fn read_u64(b: &[u8], at: usize) -> u64 {
    let mut a = [0u8; 8];
    a.copy_from_slice(&b[at..at + 8]);
    u64::from_le_bytes(a)
}

/// Decodes and fully validates one cell. `buf` must be exactly one cell.
///
/// Validation order: size, header CRC, reserved bytes, version, header length,
/// cell type, opcode, opcode/cell-type agreement, VC, flags, payload length,
/// zero padding, payload CRC. Never panics on arbitrary input.
///
/// # Errors
/// Returns the first validation failure as an [`Error`].
pub fn decode(buf: &[u8]) -> Result<(Header, &[u8]), Error> {
    let size = CellSize::from_len(buf.len())?;
    let n = size.bytes();

    let found_hcrc = read_u32(buf, 36);
    let expected_hcrc = crc32(&buf[..36]);
    if found_hcrc != expected_hcrc {
        return Err(Error::HeaderCrcMismatch {
            expected: expected_hcrc,
            found: found_hcrc,
        });
    }
    if buf[11] != 0 {
        return Err(Error::ReservedNonZero("header byte 11"));
    }
    let version = ProtocolVersion::from_wire(buf[0]);
    if !version.accepts(ProtocolVersion::CURRENT) {
        return Err(Error::VersionUnsupported(buf[0]));
    }
    let header_len = read_u16(buf, 4);
    if header_len != HEADER_LEN_FIELD {
        return Err(Error::HeaderLenMismatch(header_len));
    }
    let cell_type = CellType::from_wire(buf[1])?;
    let opcode = Opcode::from_wire(read_u16(buf, 2))?;
    if opcode.cell_type() != cell_type {
        return Err(Error::OpcodeCellTypeMismatch {
            opcode: opcode as u16,
            cell_type: buf[1],
        });
    }
    let header = Header {
        version,
        cell_type,
        opcode,
        payload_len: read_u16(buf, 6),
        vc: read_u16(buf, 8),
        key_epoch: buf[10],
        sequence: read_u32(buf, 12),
        transaction_id: read_u64(buf, 16),
        address_or_tag: read_u64(buf, 24),
        flags: read_u32(buf, 32),
    };
    check_header_semantics(&header)?;

    let plen = usize::from(header.payload_len);
    let max = size.max_payload(header.flags);
    if plen > max {
        return Err(Error::PayloadTooLarge { len: plen, max });
    }
    let payload = &buf[HEADER_LEN..HEADER_LEN + plen];
    let body_end = n - if header.flags & flags::PAYLOAD_CRC != 0 {
        CRC_LEN
    } else {
        0
    };
    if buf[HEADER_LEN + plen..body_end].iter().any(|&b| b != 0) {
        return Err(Error::NonZeroPadding);
    }
    if header.flags & flags::PAYLOAD_CRC != 0 {
        let found = read_u32(buf, n - CRC_LEN);
        let expected = crc32(payload);
        if found != expected {
            return Err(Error::PayloadCrcMismatch { expected, found });
        }
    }
    Ok((header, payload))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(opcode: Opcode, flags: u32, payload: &[u8]) -> Header {
        let mut h = Header::new(opcode, 2, 0x0102_0304, payload.len() as u16);
        h.transaction_id = 0x1122_3344_5566_7788;
        h.address_or_tag = 0xAABB_CCDD_EEFF_0011;
        h.flags = flags;
        h
    }

    #[test]
    fn layout_is_byte_exact() {
        let h = sample(Opcode::ReadReq, flags::POSTED, b"\xDE\xAD");
        let mut out = [0xFFu8; 64];
        let n = encode(&h, b"\xDE\xAD", CellSize::B64, &mut out).unwrap();
        assert_eq!(n, 64);
        assert_eq!(out[0], 0x01); // version 0.1
        assert_eq!(out[1], 1); // transaction cell type
        assert_eq!(&out[2..4], &0x0010u16.to_le_bytes());
        assert_eq!(&out[4..6], &40u16.to_le_bytes());
        assert_eq!(&out[6..8], &2u16.to_le_bytes());
        assert_eq!(&out[8..10], &2u16.to_le_bytes());
        assert_eq!(&out[12..16], &0x0102_0304u32.to_le_bytes());
        assert_eq!(&out[16..24], &0x1122_3344_5566_7788u64.to_le_bytes());
        assert_eq!(&out[24..32], &0xAABB_CCDD_EEFF_0011u64.to_le_bytes());
        assert_eq!(&out[32..36], &flags::POSTED.to_le_bytes());
        assert_eq!(&out[40..42], b"\xDE\xAD");
        assert!(out[42..].iter().all(|&b| b == 0));
        let (back, payload) = decode(&out).unwrap();
        assert_eq!(back, h);
        assert_eq!(payload, b"\xDE\xAD");
    }

    /// Golden vector, computed independently with Python's zlib.crc32 (same
    /// CRC-32 definition): PING, control cell, VC 0, sequence 1, no payload,
    /// 64-byte cell. The header CRC word is the trailing `D7 BB C7 83`.
    #[test]
    fn golden_ping_cell_64() {
        const GOLDEN_HEADER: [u8; 40] = [
            0x01, 0x00, 0x01, 0x00, 0x28, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x01, 0x00,
            0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
            0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0xD7, 0xBB, 0xC7, 0x83,
        ];
        let h = Header::new(Opcode::Ping, 0, 1, 0);
        let mut buf = [0u8; 64];
        encode(&h, &[], CellSize::B64, &mut buf).unwrap();
        assert_eq!(buf[..40], GOLDEN_HEADER);
        assert!(buf[40..].iter().all(|&b| b == 0));
        assert_eq!(decode(&buf).unwrap().0, h);
    }

    #[test]
    fn every_opcode_and_size_roundtrips() {
        for op in Opcode::ALL {
            for size in CellSize::ALL {
                let payload = [0x5Au8; 7];
                let h = sample(op, 0, &payload);
                let mut buf = [0u8; 512];
                encode(&h, &payload, size, &mut buf).unwrap();
                let (back, p) = decode(&buf[..size.bytes()]).unwrap();
                assert_eq!(back, h, "{op:?} {size:?}");
                assert_eq!(p, &payload);
            }
        }
    }

    #[test]
    fn payload_crc_trailer_roundtrips_and_detects_corruption() {
        let payload = [1u8, 2, 3, 4, 5];
        let h = sample(Opcode::WritePosted, flags::PAYLOAD_CRC, &payload);
        let mut buf = [0u8; 64];
        encode(&h, &payload, CellSize::B64, &mut buf).unwrap();
        assert!(decode(&buf).is_ok());
        buf[41] ^= 0x01;
        assert!(matches!(
            decode(&buf),
            Err(Error::PayloadCrcMismatch { .. })
        ));
    }

    #[test]
    fn max_payload_respects_trailer() {
        assert_eq!(CellSize::B64.max_payload(0), 24);
        assert_eq!(CellSize::B64.max_payload(flags::PAYLOAD_CRC), 20);
        assert_eq!(CellSize::B512.max_payload(0), 472);
        let big = [0u8; 25];
        let h = Header::new(Opcode::Stream, 3, 0, 25);
        let mut buf = [0u8; 64];
        assert!(matches!(
            encode(&h, &big, CellSize::B64, &mut buf),
            Err(Error::PayloadTooLarge { len: 25, max: 24 })
        ));
    }

    #[test]
    fn header_corruption_is_detected() {
        let h = sample(Opcode::Ping, 0, &[]);
        let mut buf = [0u8; 64];
        encode(&h, &[], CellSize::B64, &mut buf).unwrap();
        buf[20] ^= 0x80;
        assert!(matches!(decode(&buf), Err(Error::HeaderCrcMismatch { .. })));
    }

    #[test]
    fn reserved_bits_and_padding_are_rejected() {
        // Build a cell with a reserved flag, bypassing encode's checks by
        // patching bytes and fixing the header CRC.
        let h = sample(Opcode::Ping, 0, &[]);
        let mut buf = [0u8; 64];
        encode(&h, &[], CellSize::B64, &mut buf).unwrap();
        buf[32] = 0x10; // reserved flag bit 4
        let c = crc32(&buf[..36]).to_le_bytes();
        buf[36..40].copy_from_slice(&c);
        assert_eq!(decode(&buf), Err(Error::ReservedFlags(0x10)));

        let mut buf = [0u8; 64];
        encode(&h, &[], CellSize::B64, &mut buf).unwrap();
        buf[50] = 1; // padding byte
        assert_eq!(decode(&buf), Err(Error::NonZeroPadding));
    }

    #[test]
    fn wrong_length_and_garbage_never_panic() {
        assert_eq!(decode(&[0u8; 65]), Err(Error::InvalidCellSize(65)));
        assert!(decode(&[0u8; 64]).is_err());
        assert!(decode(&[0xFFu8; 512]).is_err());
    }
}
