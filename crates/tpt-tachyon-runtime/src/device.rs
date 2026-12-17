// SPDX-License-Identifier: MIT OR Apache-2.0
//! The simulated device endpoint: the remote side that owns remote buffers,
//! accepts stream payloads and runs DMA descriptors. It runs in software over
//! an eth-bridge, so it stands in for a real attached device.

use std::collections::BTreeMap;

use tpt_tachyon_eth_bridge::Bridge;

use crate::wire::{decode_dma, status, Message, Op, DATA_VC};
use crate::RuntimeError;

/// Most remote buffers the device holds at once.
pub const MAX_BUFFERS: usize = 64;
/// Largest single remote buffer, in bytes.
pub const MAX_BUFFER_BYTES: u64 = 16 << 20;
/// Most bytes the device holds across all buffers.
pub const MAX_TOTAL_BYTES: u64 = 64 << 20;

/// Counters kept by the device.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DeviceStats {
    /// Messages handled.
    pub requests: u64,
    /// Requests that were refused or malformed.
    pub errors: u64,
    /// Doorbells rung.
    pub doorbells: u64,
    /// Interrupts sent to the host.
    pub interrupts: u64,
    /// Bytes written into remote buffers.
    pub bytes_written: u64,
    /// Bytes read from remote buffers.
    pub bytes_read: u64,
    /// Stream bytes received.
    pub stream_bytes: u64,
    /// Bytes moved by DMA descriptors.
    pub dma_bytes: u64,
}

/// The device side of a runtime session.
pub struct SimulatedDevice {
    bridge: Bridge,
    buffers: BTreeMap<u32, Vec<u8>>,
    next_id: u32,
    total_bytes: u64,
    stream: Vec<u8>,
    stats: DeviceStats,
}

impl SimulatedDevice {
    /// Wraps a bridge whose handshake has completed.
    #[must_use]
    pub fn new(bridge: Bridge) -> Self {
        Self {
            bridge,
            buffers: BTreeMap::new(),
            next_id: 1,
            total_bytes: 0,
            stream: Vec::new(),
            stats: DeviceStats::default(),
        }
    }

    /// Counters.
    #[must_use]
    pub fn stats(&self) -> DeviceStats {
        self.stats
    }

    /// Every stream byte received so far, in order.
    #[must_use]
    pub fn stream_received(&self) -> &[u8] {
        &self.stream
    }

    /// Contents of remote buffer `id`, if it exists.
    #[must_use]
    pub fn buffer(&self, id: u32) -> Option<&[u8]> {
        self.buffers.get(&id).map(Vec::as_slice)
    }

    /// The underlying bridge.
    #[must_use]
    pub fn bridge(&self) -> &Bridge {
        &self.bridge
    }

    /// Handles everything that has arrived so far. Never blocks. Returns the
    /// number of messages handled.
    ///
    /// # Errors
    /// Socket errors from the bridge. A malformed message is counted as an
    /// error and skipped.
    pub fn serve_once(&mut self) -> Result<usize, RuntimeError> {
        self.bridge.poll()?;
        let mut handled = 0;
        while let Some((_vc, bytes)) = self.bridge.recv() {
            handled += 1;
            match Message::decode(&bytes) {
                Ok(msg) => self.handle(msg)?,
                Err(_) => self.stats.errors += 1,
            }
        }
        Ok(handled)
    }

    fn handle(&mut self, msg: Message) -> Result<(), RuntimeError> {
        self.stats.requests += 1;
        match msg.op {
            Op::Alloc => {
                let size = msg.offset;
                if size == 0
                    || size > MAX_BUFFER_BYTES
                    || self.buffers.len() >= MAX_BUFFERS
                    || self.total_bytes + size > MAX_TOTAL_BYTES
                {
                    return self.reply_status(&msg, status::LIMIT, 0, 0);
                }
                let id = self.next_id;
                self.next_id += 1;
                self.buffers.insert(id, vec![0; size as usize]);
                self.total_bytes += size;
                self.reply_status(&msg, status::OK, id, size)
            }
            Op::Free => match self.buffers.remove(&msg.buffer) {
                Some(b) => {
                    self.total_bytes -= b.len() as u64;
                    self.reply_status(&msg, status::OK, msg.buffer, 0)
                }
                None => self.reply_status(&msg, status::NO_BUFFER, msg.buffer, 0),
            },
            Op::Write => {
                let Some(buf) = self.buffers.get_mut(&msg.buffer) else {
                    return self.reply_status(&msg, status::NO_BUFFER, msg.buffer, 0);
                };
                let Some(end) = msg.offset.checked_add(msg.body.len() as u64) else {
                    return self.reply_status(&msg, status::OUT_OF_RANGE, msg.buffer, 0);
                };
                if end > buf.len() as u64 {
                    return self.reply_status(&msg, status::OUT_OF_RANGE, msg.buffer, 0);
                }
                let start = msg.offset as usize;
                buf[start..start + msg.body.len()].copy_from_slice(&msg.body);
                self.stats.bytes_written += msg.body.len() as u64;
                self.reply_status(&msg, status::OK, msg.buffer, msg.body.len() as u64)
            }
            Op::Read => {
                let Some(len_bytes) = msg.body.get(..4) else {
                    self.stats.errors += 1;
                    return self.reply_status(&msg, status::BAD_REQUEST, msg.buffer, 0);
                };
                let len =
                    u32::from_le_bytes([len_bytes[0], len_bytes[1], len_bytes[2], len_bytes[3]]);
                let Some(buf) = self.buffers.get(&msg.buffer) else {
                    return self.reply_status(&msg, status::NO_BUFFER, msg.buffer, 0);
                };
                let end = msg.offset.saturating_add(u64::from(len));
                if end > buf.len() as u64 {
                    return self.reply_status(&msg, status::OUT_OF_RANGE, msg.buffer, 0);
                }
                let start = msg.offset as usize;
                let data = buf[start..start + len as usize].to_vec();
                self.stats.bytes_read += u64::from(len);
                let reply = Message::new(Op::ReadCpl, msg.tag, msg.buffer, msg.offset, data);
                self.send(&reply)
            }
            Op::Doorbell => {
                self.stats.doorbells += 1;
                self.reply_status(&msg, status::OK, 0, 0)
            }
            Op::Stream => {
                self.stats.stream_bytes += msg.body.len() as u64;
                self.stream.extend_from_slice(&msg.body);
                Ok(())
            }
            Op::Dma => {
                let Some(d) = decode_dma(&msg.body) else {
                    return self.reply_status(&msg, status::BAD_REQUEST, 0, 0);
                };
                let src_ok = self.range_ok(d.src, d.src_off, u64::from(d.len));
                let dst_ok = self.range_ok(d.dst, d.dst_off, u64::from(d.len));
                if !(src_ok && dst_ok) {
                    return self.reply_status(&msg, status::OUT_OF_RANGE, 0, 0);
                }
                let data = self.buffers[&d.src]
                    [d.src_off as usize..d.src_off as usize + d.len as usize]
                    .to_vec();
                let dst = self.buffers.get_mut(&d.dst).expect("checked above");
                dst[d.dst_off as usize..d.dst_off as usize + d.len as usize].copy_from_slice(&data);
                self.stats.dma_bytes += u64::from(d.len);
                self.reply_status(&msg, status::OK, 0, u64::from(d.len))?;
                // Completion interrupt for this request.
                self.stats.interrupts += 1;
                self.send(&Message::new(Op::Interrupt, msg.tag, 0, 0, Vec::new()))
            }
            // Replies and interrupts travel host-to-device only as acknowledgements,
            // so the device treats them as malformed.
            Op::Ack | Op::ReadCpl | Op::Interrupt => {
                self.stats.errors += 1;
                Ok(())
            }
        }
    }

    fn range_ok(&self, id: u32, off: u64, len: u64) -> bool {
        match self.buffers.get(&id) {
            Some(b) => off
                .checked_add(len)
                .is_some_and(|end| end <= b.len() as u64),
            None => false,
        }
    }

    fn reply_status(
        &mut self,
        req: &Message,
        code: u8,
        buffer: u32,
        offset: u64,
    ) -> Result<(), RuntimeError> {
        if code != status::OK {
            self.stats.errors += 1;
        }
        let mut reply = Message::new(Op::Ack, req.tag, buffer, offset, Vec::new());
        reply.status = code;
        self.send(&reply)
    }

    fn send(&mut self, msg: &Message) -> Result<(), RuntimeError> {
        let vc = if msg.op == Op::ReadCpl {
            DATA_VC
        } else {
            msg.op.vc()
        };
        self.bridge.send(vc, &msg.encode())?;
        Ok(())
    }
}
