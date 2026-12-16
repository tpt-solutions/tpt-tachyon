// SPDX-License-Identifier: MIT OR Apache-2.0
//! DMA descriptors and chunking into cells (spec §13 DMA_DESC, §20.2).
//!
//! Descriptor body (22 bytes, fits a 64-byte cell with no CRC trailer):
//! `src u64 | dst u64 | len u32 | vc u8 | reserved u8 (must be 0)`, all LE.

use tpt_tachyon_core::cell::MAX_VC;

use crate::TxnError;

/// Encoded descriptor size.
pub const DESCRIPTOR_LEN: usize = 22;

/// A DMA transfer request.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DmaDescriptor {
    /// Source address.
    pub src: u64,
    /// Destination address.
    pub dst: u64,
    /// Transfer length in bytes (non-zero).
    pub len: u32,
    /// Virtual channel carrying the data (0..=15).
    pub vc: u8,
}

impl DmaDescriptor {
    /// Encodes the descriptor.
    #[must_use]
    pub fn encode(&self) -> [u8; DESCRIPTOR_LEN] {
        let mut b = [0u8; DESCRIPTOR_LEN];
        b[0..8].copy_from_slice(&self.src.to_le_bytes());
        b[8..16].copy_from_slice(&self.dst.to_le_bytes());
        b[16..20].copy_from_slice(&self.len.to_le_bytes());
        b[20] = self.vc;
        b
    }

    /// Decodes and validates a descriptor body.
    ///
    /// # Errors
    /// [`TxnError::Malformed`] for wrong length, zero length, bad VC or non-zero reserved byte.
    pub fn decode(body: &[u8]) -> Result<Self, TxnError> {
        if body.len() != DESCRIPTOR_LEN {
            return Err(TxnError::Malformed("DMA_DESC body length"));
        }
        let mut src = [0u8; 8];
        src.copy_from_slice(&body[0..8]);
        let mut dst = [0u8; 8];
        dst.copy_from_slice(&body[8..16]);
        let len = u32::from_le_bytes([body[16], body[17], body[18], body[19]]);
        let vc = body[20];
        if body[21] != 0 {
            return Err(TxnError::Malformed("DMA_DESC reserved byte"));
        }
        if len == 0 {
            return Err(TxnError::Malformed("DMA_DESC length is zero"));
        }
        if u16::from(vc) >= MAX_VC {
            return Err(TxnError::Malformed("DMA_DESC vc out of range"));
        }
        Ok(Self {
            src: u64::from_le_bytes(src),
            dst: u64::from_le_bytes(dst),
            len,
            vc,
        })
    }

    /// Iterator over the cell-sized chunks of this transfer.
    #[must_use]
    pub fn chunks(&self, max_payload: usize) -> Chunks {
        Chunks {
            total: u64::from(self.len),
            offset: 0,
            max: max_payload.max(1) as u64,
        }
    }
}

/// One chunk of a DMA transfer, carried by one cell.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Chunk {
    /// Byte offset within the transfer.
    pub offset: u64,
    /// Bytes in this chunk (at most the max payload).
    pub len: u32,
    /// True for the final chunk (set LAST_IN_TXN on its cell).
    pub last: bool,
}

/// Iterator produced by [`DmaDescriptor::chunks`].
#[derive(Clone, Copy, Debug)]
pub struct Chunks {
    total: u64,
    offset: u64,
    max: u64,
}

impl Iterator for Chunks {
    type Item = Chunk;

    fn next(&mut self) -> Option<Chunk> {
        if self.offset >= self.total {
            return None;
        }
        let len = (self.total - self.offset).min(self.max);
        let chunk = Chunk {
            offset: self.offset,
            len: len as u32,
            last: self.offset + len == self.total,
        };
        self.offset += len;
        Some(chunk)
    }
}

/// Number of cells needed for a transfer of `len` bytes.
#[must_use]
pub fn cell_count(len: u64, max_payload: usize) -> u64 {
    let max = max_payload.max(1) as u64;
    len.div_ceil(max)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn descriptor_roundtrip() {
        let d = DmaDescriptor {
            src: 0x1000,
            dst: 0xFFFF_0000,
            len: 256 * 1024 * 1024,
            vc: 2,
        };
        let b = d.encode();
        assert_eq!(DmaDescriptor::decode(&b), Ok(d));
    }

    #[test]
    fn malformed_descriptors_are_rejected() {
        let mut b = DmaDescriptor {
            src: 0,
            dst: 0,
            len: 1,
            vc: 0,
        }
        .encode();
        b[21] = 1;
        assert!(DmaDescriptor::decode(&b).is_err());
        let zero = DmaDescriptor {
            src: 0,
            dst: 0,
            len: 0,
            vc: 0,
        }
        .encode();
        assert!(DmaDescriptor::decode(&zero).is_err());
        let bad_vc = DmaDescriptor {
            src: 0,
            dst: 0,
            len: 1,
            vc: 16,
        }
        .encode();
        assert!(DmaDescriptor::decode(&bad_vc).is_err());
    }

    #[test]
    fn chunking_covers_transfer_exactly() {
        let d = DmaDescriptor {
            src: 0,
            dst: 0,
            len: 1000,
            vc: 2,
        };
        let chunks: [Chunk; 4] = {
            let mut it = d.chunks(256);
            let mut out = [Chunk {
                offset: 0,
                len: 0,
                last: false,
            }; 4];
            for slot in out.iter_mut() {
                *slot = it.next().unwrap();
            }
            assert_eq!(it.next(), None);
            out
        };
        let total: u32 = chunks.iter().map(|c| c.len).sum();
        assert_eq!(total, 1000);
        assert_eq!(chunks[3].len, 232);
        assert!(chunks[3].last);
        assert!(!chunks[0].last);
        assert_eq!(cell_count(1000, 256), 4);
        assert_eq!(cell_count(256, 256), 1);
    }
}
