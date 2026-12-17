// SPDX-License-Identifier: MIT OR Apache-2.0
//! Runtime message format. Each message is one message on the eth-bridge
//! (which fragments it into cells). Layout, little-endian:
//!
//! | offset | size | field |
//! |---|---|---|
//! | 0 | 1 | `op` |
//! | 1 | 1 | `status` (replies; 0 = OK) |
//! | 2 | 4 | `tag` (matches a request to its reply) |
//! | 6 | 4 | `buffer` (remote buffer id) |
//! | 10 | 8 | `offset` (byte offset, or size for ALLOC, or bytes moved for ACK) |
//! | 18 | n | body |

use crate::RuntimeError;

/// Header length in bytes.
pub const HEADER_LEN: usize = 18;
/// Control traffic (alloc, free, doorbell, DMA, acknowledgements, interrupts).
pub const CONTROL_VC: u8 = 0;
/// Remote buffer data (write, read, read completion).
pub const DATA_VC: u8 = 2;
/// Stream payloads.
pub const STREAM_VC: u8 = 3;
/// Length of a DMA descriptor body.
pub const DMA_DESC_LEN: usize = 28;

/// Status codes carried in replies.
pub mod status {
    /// Request completed.
    pub const OK: u8 = 0;
    /// No remote buffer with that id.
    pub const NO_BUFFER: u8 = 1;
    /// Access outside the buffer.
    pub const OUT_OF_RANGE: u8 = 2;
    /// Device resource limit reached.
    pub const LIMIT: u8 = 3;
    /// Malformed request.
    pub const BAD_REQUEST: u8 = 4;
}

/// Message operations.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Op {
    /// Allocate a remote buffer of `offset` bytes. Reply: `Ack` with `buffer` set.
    Alloc = 1,
    /// Free remote buffer `buffer`. Reply: `Ack`.
    Free = 2,
    /// Write `body` at `offset` in `buffer`. Reply: `Ack`.
    Write = 3,
    /// Read `body` (a 4-byte length) at `offset` in `buffer`. Reply: `ReadCpl`.
    Read = 4,
    /// Reply to a request. `status` says whether it succeeded.
    Ack = 5,
    /// Read data reply. `body` holds the bytes read.
    ReadCpl = 6,
    /// Doorbell: the host signals new work. Reply: `Ack`.
    Doorbell = 8,
    /// Completion notification from the device for request `tag`.
    Interrupt = 9,
    /// Stream payload in `body`. No reply.
    Stream = 10,
    /// DMA copy described by `body` (see [`encode_dma`]). Reply: `Ack`, then `Interrupt`.
    Dma = 11,
}

impl Op {
    /// Parses an operation byte.
    #[must_use]
    pub fn from_u8(v: u8) -> Option<Op> {
        Some(match v {
            1 => Op::Alloc,
            2 => Op::Free,
            3 => Op::Write,
            4 => Op::Read,
            5 => Op::Ack,
            6 => Op::ReadCpl,
            8 => Op::Doorbell,
            9 => Op::Interrupt,
            10 => Op::Stream,
            11 => Op::Dma,
            _ => return None,
        })
    }

    /// Virtual channel this operation travels on.
    #[must_use]
    pub const fn vc(self) -> u8 {
        match self {
            Op::Write | Op::Read | Op::ReadCpl => DATA_VC,
            Op::Stream => STREAM_VC,
            _ => CONTROL_VC,
        }
    }
}

/// One runtime message.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Message {
    /// Operation.
    pub op: Op,
    /// Reply status (see [`status`]).
    pub status: u8,
    /// Request tag.
    pub tag: u32,
    /// Remote buffer id.
    pub buffer: u32,
    /// Offset, size or byte count, depending on the operation.
    pub offset: u64,
    /// Operation-specific payload.
    pub body: Vec<u8>,
}

impl Message {
    /// Builds a message with status OK and no buffer.
    #[must_use]
    pub fn new(op: Op, tag: u32, buffer: u32, offset: u64, body: Vec<u8>) -> Self {
        Self {
            op,
            status: status::OK,
            tag,
            buffer,
            offset,
            body,
        }
    }

    /// Serialises the message.
    #[must_use]
    pub fn encode(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(HEADER_LEN + self.body.len());
        out.push(self.op as u8);
        out.push(self.status);
        out.extend_from_slice(&self.tag.to_le_bytes());
        out.extend_from_slice(&self.buffer.to_le_bytes());
        out.extend_from_slice(&self.offset.to_le_bytes());
        out.extend_from_slice(&self.body);
        out
    }

    /// Parses a message.
    ///
    /// # Errors
    /// [`RuntimeError::Protocol`] if the bytes are too short or the operation is unknown.
    pub fn decode(bytes: &[u8]) -> Result<Self, RuntimeError> {
        if bytes.len() < HEADER_LEN {
            return Err(RuntimeError::Protocol("message shorter than header"));
        }
        let op = Op::from_u8(bytes[0]).ok_or(RuntimeError::Protocol("unknown operation"))?;
        Ok(Self {
            op,
            status: bytes[1],
            tag: u32::from_le_bytes([bytes[2], bytes[3], bytes[4], bytes[5]]),
            buffer: u32::from_le_bytes([bytes[6], bytes[7], bytes[8], bytes[9]]),
            offset: u64::from_le_bytes([
                bytes[10], bytes[11], bytes[12], bytes[13], bytes[14], bytes[15], bytes[16],
                bytes[17],
            ]),
            body: bytes[HEADER_LEN..].to_vec(),
        })
    }
}

/// A DMA descriptor: copy `len` bytes from `(src, src_off)` to `(dst, dst_off)`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DmaDescriptor {
    /// Source buffer id.
    pub src: u32,
    /// Source offset.
    pub src_off: u64,
    /// Destination buffer id.
    pub dst: u32,
    /// Destination offset.
    pub dst_off: u64,
    /// Bytes to copy.
    pub len: u32,
}

/// Encodes a DMA descriptor body.
#[must_use]
pub fn encode_dma(d: &DmaDescriptor) -> Vec<u8> {
    let mut out = Vec::with_capacity(DMA_DESC_LEN);
    out.extend_from_slice(&d.src.to_le_bytes());
    out.extend_from_slice(&d.src_off.to_le_bytes());
    out.extend_from_slice(&d.dst.to_le_bytes());
    out.extend_from_slice(&d.dst_off.to_le_bytes());
    out.extend_from_slice(&d.len.to_le_bytes());
    out
}

/// Decodes a DMA descriptor body. Returns `None` if the length is wrong.
#[must_use]
pub fn decode_dma(body: &[u8]) -> Option<DmaDescriptor> {
    if body.len() != DMA_DESC_LEN {
        return None;
    }
    let u32_at = |i: usize| u32::from_le_bytes([body[i], body[i + 1], body[i + 2], body[i + 3]]);
    let u64_at = |i: usize| {
        let mut b = [0u8; 8];
        b.copy_from_slice(&body[i..i + 8]);
        u64::from_le_bytes(b)
    };
    Some(DmaDescriptor {
        src: u32_at(0),
        src_off: u64_at(4),
        dst: u32_at(12),
        dst_off: u64_at(16),
        len: u32_at(24),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn message_round_trip() {
        let m = Message::new(Op::Write, 7, 3, 4096, vec![1, 2, 3]);
        assert_eq!(Message::decode(&m.encode()), Ok(m));
    }

    #[test]
    fn short_or_unknown_messages_are_rejected() {
        assert!(Message::decode(&[1, 2, 3]).is_err());
        let mut bytes = Message::new(Op::Ack, 0, 0, 0, vec![]).encode();
        bytes[0] = 0xEE;
        assert!(Message::decode(&bytes).is_err());
    }

    #[test]
    fn dma_descriptor_round_trip_and_length_check() {
        let d = DmaDescriptor {
            src: 1,
            src_off: 2,
            dst: 3,
            dst_off: 4,
            len: 5,
        };
        let body = encode_dma(&d);
        assert_eq!(body.len(), DMA_DESC_LEN);
        assert_eq!(decode_dma(&body), Some(d));
        assert_eq!(decode_dma(&body[..27]), None);
    }

    #[test]
    fn every_operation_round_trips_through_its_byte() {
        for op in [
            Op::Alloc,
            Op::Free,
            Op::Write,
            Op::Read,
            Op::Ack,
            Op::ReadCpl,
            Op::Doorbell,
            Op::Interrupt,
            Op::Stream,
            Op::Dma,
        ] {
            assert_eq!(Op::from_u8(op as u8), Some(op));
        }
    }
}
