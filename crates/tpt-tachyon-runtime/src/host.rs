// SPDX-License-Identifier: MIT OR Apache-2.0
//! The host side: the remote-buffer, stream, DMA and doorbell API.
//!
//! Every call is a request and a matching reply, found by tag. Messages that
//! arrive for other requests (interrupts, replies to other calls) are queued
//! until someone asks for them, so calls can be made in any order.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use tpt_tachyon_eth_bridge::{Bridge, BridgeError};

use crate::wire::{encode_dma, status, DmaDescriptor, Message, Op};
use crate::RuntimeError;

/// Time a request waits for its reply by default.
pub const DEFAULT_TIMEOUT: Duration = Duration::from_secs(5);

/// A remote buffer owned by the device.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RemoteBuffer {
    id: u32,
    len: u64,
}

impl RemoteBuffer {
    /// Device-side identifier.
    #[must_use]
    pub fn id(&self) -> u32 {
        self.id
    }

    /// Size in bytes.
    #[must_use]
    pub fn len(&self) -> u64 {
        self.len
    }

    /// Whether the buffer has zero length (never true for a buffer the device allocated).
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }
}

/// Host side of a runtime session.
pub struct Host {
    bridge: Bridge,
    next_tag: u32,
    pending: VecDeque<Message>,
    timeout: Duration,
    interrupts: u64,
}

impl Host {
    /// Wraps a bridge whose handshake has completed.
    #[must_use]
    pub fn new(bridge: Bridge) -> Self {
        Self {
            bridge,
            next_tag: 1,
            pending: VecDeque::new(),
            timeout: DEFAULT_TIMEOUT,
            interrupts: 0,
        }
    }

    /// Sets how long a request waits for its reply.
    #[must_use]
    pub fn with_timeout(mut self, timeout: Duration) -> Self {
        self.timeout = timeout;
        self
    }

    /// The underlying bridge (for telemetry, link state and statistics).
    #[must_use]
    pub fn bridge(&self) -> &Bridge {
        &self.bridge
    }

    /// Interrupts received from the device so far.
    #[must_use]
    pub fn interrupts_seen(&self) -> u64 {
        self.interrupts
    }

    /// Allocates a remote buffer of `len` bytes.
    ///
    /// # Errors
    /// [`RuntimeError::Device`] if the device refuses (limit reached or bad size).
    pub fn alloc(&mut self, len: u64) -> Result<RemoteBuffer, RuntimeError> {
        let r = self.request(Op::Alloc, 0, len, Vec::new())?;
        Ok(RemoteBuffer {
            id: r.buffer,
            len: r.offset,
        })
    }

    /// Frees a remote buffer.
    ///
    /// # Errors
    /// [`RuntimeError::Device`] with `NO_BUFFER` if it was already freed.
    pub fn free(&mut self, buf: RemoteBuffer) -> Result<(), RuntimeError> {
        self.request(Op::Free, buf.id, 0, Vec::new()).map(|_| ())
    }

    /// Writes `data` at `offset` in `buf`. Checked locally first, so an out-of-range
    /// write is refused without sending anything.
    ///
    /// # Errors
    /// [`RuntimeError::Bounds`] locally, or a device error.
    pub fn write(
        &mut self,
        buf: &RemoteBuffer,
        offset: u64,
        data: &[u8],
    ) -> Result<(), RuntimeError> {
        check_bounds(buf, offset, data.len() as u64)?;
        // The reply confirms the device stored the bytes before the call returns.
        self.request(Op::Write, buf.id, offset, data.to_vec())
            .map(|_| ())
    }

    /// Reads `len` bytes at `offset` in `buf`.
    ///
    /// # Errors
    /// [`RuntimeError::Bounds`] locally, or a device error.
    pub fn read(
        &mut self,
        buf: &RemoteBuffer,
        offset: u64,
        len: u32,
    ) -> Result<Vec<u8>, RuntimeError> {
        check_bounds(buf, offset, u64::from(len))?;
        let r = self.request(Op::Read, buf.id, offset, len.to_le_bytes().to_vec())?;
        Ok(r.body)
    }

    /// Copies `len` bytes between two remote buffers with the device's DMA engine.
    /// Returns the bytes moved.
    ///
    /// # Errors
    /// [`RuntimeError::Device`] if either range is invalid.
    pub fn dma(
        &mut self,
        src: &RemoteBuffer,
        src_off: u64,
        dst: &RemoteBuffer,
        dst_off: u64,
        len: u32,
    ) -> Result<u64, RuntimeError> {
        check_bounds(src, src_off, u64::from(len))?;
        check_bounds(dst, dst_off, u64::from(len))?;
        let body = encode_dma(&DmaDescriptor {
            src: src.id,
            src_off,
            dst: dst.id,
            dst_off,
            len,
        });
        let r = self.request(Op::Dma, 0, 0, body)?;
        Ok(r.offset)
    }

    /// Rings the device doorbell and waits for it to acknowledge.
    ///
    /// # Errors
    /// Timeout or bridge errors.
    pub fn doorbell(&mut self) -> Result<(), RuntimeError> {
        self.request(Op::Doorbell, 0, 0, Vec::new()).map(|_| ())
    }

    /// Sends `data` on the stream channel. Streams have no reply, so this returns
    /// once the bytes are handed to the bridge. Delivery is in order within the stream.
    ///
    /// # Errors
    /// Bridge errors.
    pub fn stream_send(&mut self, data: &[u8]) -> Result<(), RuntimeError> {
        let msg = Message::new(Op::Stream, 0, 0, 0, data.to_vec());
        self.bridge.send(crate::wire::STREAM_VC, &msg.encode())?;
        Ok(())
    }

    fn request(
        &mut self,
        op: Op,
        buffer: u32,
        offset: u64,
        body: Vec<u8>,
    ) -> Result<Message, RuntimeError> {
        let tag = self.next_tag;
        self.next_tag = self.next_tag.wrapping_add(1).max(1);
        let msg = Message::new(op, tag, buffer, offset, body);
        self.bridge.send(op.vc(), &msg.encode())?;

        let deadline = Instant::now() + self.timeout;
        loop {
            if let Some(i) = self.pending.iter().position(|m| is_reply_to(m, tag)) {
                let reply = self
                    .pending
                    .remove(i)
                    .ok_or(RuntimeError::Protocol("queue changed"))?;
                return if reply.status == status::OK {
                    Ok(reply)
                } else {
                    Err(RuntimeError::Device(reply.status))
                };
            }
            let remaining = deadline
                .checked_duration_since(Instant::now())
                .ok_or(RuntimeError::Timeout)?;
            let (_vc, bytes) = match self.bridge.recv_timeout(remaining) {
                Ok(m) => m,
                Err(BridgeError::HandshakeTimeout) => return Err(RuntimeError::Timeout),
                Err(e) => return Err(RuntimeError::Bridge(e)),
            };
            let m = Message::decode(&bytes)?;
            if m.op == Op::Interrupt {
                self.interrupts += 1;
            }
            self.pending.push_back(m);
        }
    }
}

fn is_reply_to(m: &Message, tag: u32) -> bool {
    m.tag == tag && matches!(m.op, Op::Ack | Op::ReadCpl)
}

fn check_bounds(buf: &RemoteBuffer, offset: u64, len: u64) -> Result<(), RuntimeError> {
    match offset.checked_add(len) {
        Some(end) if end <= buf.len => Ok(()),
        _ => Err(RuntimeError::Bounds),
    }
}
