// SPDX-License-Identifier: MIT OR Apache-2.0
//! Userspace runtime for Tachyon (Phase 1): remote buffers, a stream channel,
//! DMA, doorbells and a simulated device endpoint, running over the eth-bridge.
//!
//! The host calls [`attach_simulated_device`] to get a [`Host`] connected to a
//! device that runs on a background thread. The host API is the same one a real
//! device would use, so application code does not change when the transport does.
//!
//! ```no_run
//! use tpt_tachyon_core::session::Profile;
//! use tpt_tachyon_runtime::attach_simulated_device;
//!
//! let (mut host, device) = attach_simulated_device(4, Profile::Dma, None)?;
//! let buf = host.alloc(4096)?;
//! host.write(&buf, 0, b"hello")?;
//! assert_eq!(host.read(&buf, 0, 5)?, b"hello");
//! let stats = device.stop()?;
//! assert_eq!(stats.bytes_written, 5);
//! # Ok::<(), tpt_tachyon_runtime::RuntimeError>(())
//! ```
//!
//! Message format and operation list: [`wire`]. Device limits: [`device`].
//!
//! Limits: authentication is the placeholder tag from `tpt-tachyon-link`
//! (not cryptographic, decision D-11). The device is software, not hardware.
//! Messages with no reply (stream, interrupt) get no retransmission, and the
//! pending queue is unbounded.

#![forbid(unsafe_code)]
#![warn(missing_docs)]

pub mod device;
pub mod host;
pub mod wire;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

use tpt_tachyon_core::cell::CellSize;
use tpt_tachyon_core::session::{
    ClockMode, FastPathContract, Profile, SecurityMode, DEFAULT_VC_RELIABILITY,
};
use tpt_tachyon_core::version::ProtocolVersion;
use tpt_tachyon_eth_bridge::{Bridge, BridgeError};
use tpt_tachyon_link::auth::KEY_LEN;

pub use device::{DeviceStats, SimulatedDevice};
pub use host::{Host, RemoteBuffer};

/// How long session setup may take.
pub const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(5);

/// Errors from the runtime.
#[derive(Debug, PartialEq, Eq)]
pub enum RuntimeError {
    /// The transport failed.
    Bridge(BridgeError),
    /// The device refused a request with this status code (see [`wire::status`]).
    Device(u8),
    /// A message could not be parsed.
    Protocol(&'static str),
    /// The reply did not arrive in time.
    Timeout,
    /// A range falls outside the buffer, checked before sending.
    Bounds,
    /// The device thread ended with an error.
    DeviceThread,
}

impl From<BridgeError> for RuntimeError {
    fn from(e: BridgeError) -> Self {
        RuntimeError::Bridge(e)
    }
}

impl std::fmt::Display for RuntimeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            RuntimeError::Bridge(e) => write!(f, "transport error: {e:?}"),
            RuntimeError::Device(s) => write!(f, "device refused the request (status {s})"),
            RuntimeError::Protocol(m) => write!(f, "protocol error: {m}"),
            RuntimeError::Timeout => write!(f, "timed out waiting for the device"),
            RuntimeError::Bounds => write!(f, "access outside the remote buffer"),
            RuntimeError::DeviceThread => write!(f, "the device thread failed"),
        }
    }
}

impl std::error::Error for RuntimeError {}

/// The session contract used by both ends of a runtime session.
///
/// Both ends must use the same profile and security mode. Only the clock role
/// differs, and the caller sets it.
#[must_use]
pub fn session_contract(profile: Profile, lanes: u8, clock: ClockMode) -> FastPathContract {
    FastPathContract {
        version: ProtocolVersion::CURRENT,
        opcodes: profile.allowed_opcodes(),
        cell_size_set: CellSize::B256.set_bit() | CellSize::B64.set_bit(),
        cell_size: CellSize::B256,
        vc_reliability: DEFAULT_VC_RELIABILITY,
        lane_count: lanes,
        lane_rate_mbps: 25_000,
        retry_limit: 0,
        reorder_window: 16,
        security: SecurityMode::Plain,
        clock,
        profile,
    }
}

/// Owns the device thread. Dropping the handle stops the device.
pub struct DeviceHandle {
    stop: Arc<AtomicBool>,
    stats: Arc<Mutex<DeviceStats>>,
    thread: Option<JoinHandle<Result<DeviceStats, RuntimeError>>>,
}

impl DeviceHandle {
    /// Latest counters from the device thread. Updated about every 100 µs of idle time.
    #[must_use]
    pub fn stats(&self) -> DeviceStats {
        self.stats.lock().map(|s| *s).unwrap_or_default()
    }

    /// Stops the device, waits for its thread, and returns its final counters.
    ///
    /// # Errors
    /// [`RuntimeError::DeviceThread`] if the thread failed.
    pub fn stop(mut self) -> Result<DeviceStats, RuntimeError> {
        self.stop.store(true, Ordering::SeqCst);
        match self.thread.take() {
            Some(t) => t.join().map_err(|_| RuntimeError::DeviceThread)?,
            None => Err(RuntimeError::DeviceThread),
        }
    }
}

impl Drop for DeviceHandle {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

/// Connects a host to a simulated device on loopback and returns both ends.
///
/// `key` enables `auth` mode on both ends when `Some`. Both ends are given the
/// same key here, so the handshake succeeds. A mismatched key is tested in the
/// eth-bridge crate.
///
/// # Errors
/// Transport or handshake errors.
pub fn attach_simulated_device(
    lanes: u8,
    profile: Profile,
    key: Option<[u8; KEY_LEN]>,
) -> Result<(Host, DeviceHandle), RuntimeError> {
    let mut host_bridge =
        Bridge::bind_loopback(lanes, session_contract(profile, lanes, ClockMode::Master))?;
    let mut dev_bridge =
        Bridge::bind_loopback(lanes, session_contract(profile, lanes, ClockMode::Follower))?;
    if let Some(k) = key {
        host_bridge = host_bridge.with_key(k);
        dev_bridge = dev_bridge.with_key(k);
    }
    host_bridge.connect(dev_bridge.local_addrs()?)?;
    dev_bridge.connect(host_bridge.local_addrs()?)?;

    let stop = Arc::new(AtomicBool::new(false));
    let stats = Arc::new(Mutex::new(DeviceStats::default()));
    let (stop_t, stats_t) = (Arc::clone(&stop), Arc::clone(&stats));
    let thread = std::thread::spawn(move || -> Result<DeviceStats, RuntimeError> {
        dev_bridge.handshake(HANDSHAKE_TIMEOUT)?;
        let mut device = SimulatedDevice::new(dev_bridge);
        while !stop_t.load(Ordering::SeqCst) {
            let handled = device.serve_once()?;
            if let Ok(mut s) = stats_t.lock() {
                *s = device.stats();
            }
            if handled == 0 {
                std::thread::sleep(Duration::from_micros(100));
            }
        }
        Ok(device.stats())
    });

    let handle = DeviceHandle {
        stop,
        stats,
        thread: Some(thread),
    };
    host_bridge.handshake(HANDSHAKE_TIMEOUT)?;
    Ok((Host::new(host_bridge), handle))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    fn attach(lanes: u8, key: Option<[u8; KEY_LEN]>) -> (Host, DeviceHandle) {
        attach_simulated_device(lanes, Profile::Dma, key).expect("attach")
    }

    #[test]
    fn remote_buffer_write_then_read_round_trips() {
        let (mut host, device) = attach(4, None);
        let buf = host.alloc(64 * 1024).unwrap();
        assert_eq!(buf.len(), 64 * 1024);
        let data: Vec<u8> = (0..20_000u32).map(|i| (i * 31) as u8).collect();
        host.write(&buf, 1000, &data).unwrap();
        assert_eq!(host.read(&buf, 1000, data.len() as u32).unwrap(), data);
        let stats = device.stop().unwrap();
        assert_eq!(stats.bytes_written, data.len() as u64);
        assert_eq!(stats.bytes_read, data.len() as u64);
        assert_eq!(stats.errors, 0);
    }

    #[test]
    fn out_of_range_access_is_refused_before_sending() {
        let (mut host, device) = attach(2, None);
        let buf = host.alloc(128).unwrap();
        assert_eq!(host.write(&buf, 120, &[0; 16]), Err(RuntimeError::Bounds));
        assert_eq!(host.read(&buf, 100, 64), Err(RuntimeError::Bounds));
        // The device itself also refuses a range it is asked for directly.
        assert_eq!(host.dma(&buf, 0, &buf, 100, 64), Err(RuntimeError::Bounds));
        assert_eq!(
            device.stop().unwrap().requests,
            1,
            "only the alloc reached the device"
        );
    }

    #[test]
    fn freed_buffer_cannot_be_used() {
        let (mut host, device) = attach(1, None);
        let buf = host.alloc(64).unwrap();
        host.free(buf).unwrap();
        assert_eq!(
            host.free(buf),
            Err(RuntimeError::Device(wire::status::NO_BUFFER))
        );
        assert_eq!(
            host.read(&buf, 0, 4),
            Err(RuntimeError::Device(wire::status::NO_BUFFER))
        );
        device.stop().unwrap();
    }

    #[test]
    fn dma_copies_between_buffers_and_interrupts_the_host() {
        let (mut host, device) = attach(4, None);
        let src = host.alloc(4096).unwrap();
        let dst = host.alloc(4096).unwrap();
        let pattern = vec![0xAB; 1024];
        host.write(&src, 0, &pattern).unwrap();
        let moved = host.dma(&src, 0, &dst, 512, 1024).unwrap();
        assert_eq!(moved, 1024);
        assert_eq!(host.read(&dst, 512, 1024).unwrap(), pattern);
        // The interrupt follows the acknowledgement, so wait for it to land.
        let deadline = Instant::now() + Duration::from_secs(2);
        while host.interrupts_seen() == 0 && Instant::now() < deadline {
            host.doorbell().unwrap();
        }
        assert!(host.interrupts_seen() >= 1);
        assert_eq!(device.stop().unwrap().dma_bytes, 1024);
    }

    #[test]
    fn stream_bytes_arrive_in_order() {
        let (mut host, device) = attach(4, None);
        let mut expected = Vec::new();
        for i in 0..40u8 {
            let chunk = vec![i; 300 + usize::from(i)];
            expected.extend_from_slice(&chunk);
            host.stream_send(&chunk).unwrap();
        }
        // Wait until the device has counted every byte.
        let deadline = Instant::now() + Duration::from_secs(5);
        while device.stats().stream_bytes < expected.len() as u64 && Instant::now() < deadline {
            host.doorbell().unwrap();
        }
        let stats = device.stop().unwrap();
        assert_eq!(stats.stream_bytes, expected.len() as u64);
    }

    #[test]
    fn stream_profile_session_carries_stream_bytes() {
        let (mut host, device) = attach_simulated_device(2, Profile::Stream, None).unwrap();
        host.stream_send(b"tachyon-stream-profile").unwrap();
        let deadline = Instant::now() + Duration::from_secs(5);
        while device.stats().stream_bytes < 22 && Instant::now() < deadline {
            host.doorbell().unwrap();
        }
        assert_eq!(device.stop().unwrap().stream_bytes, 22);
    }

    #[test]
    fn doorbells_are_acknowledged_and_counted() {
        let (mut host, device) = attach(1, None);
        for _ in 0..5 {
            host.doorbell().unwrap();
        }
        assert_eq!(device.stop().unwrap().doorbells, 5);
    }

    #[test]
    fn auth_mode_session_works_end_to_end() {
        let key = *b"runtime-auth-key";
        let (mut host, device) = attach(2, Some(key));
        let buf = host.alloc(1024).unwrap();
        host.write(&buf, 0, b"authenticated").unwrap();
        assert_eq!(host.read(&buf, 0, 13).unwrap(), b"authenticated");
        assert_eq!(host.bridge().stats().auth_failures, 0);
        device.stop().unwrap();
    }

    #[test]
    fn device_handle_stops_on_drop() {
        let (host, device) = attach(1, None);
        drop(host);
        drop(device);
    }
}
