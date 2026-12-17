// SPDX-License-Identifier: MIT OR Apache-2.0
//! Measures the timing the eth-bridge depends on, on this machine:
//!
//! 1. Sleep overshoot: how late `thread::sleep(200 µs)` returns. The bridge
//!    polls with this sleep, so it sets a floor on wake-up jitter.
//! 2. Loopback round trip: a one-cell message from A to B and back, timed on A.
//!
//! Usage: `cargo run -p tpt-tachyon-eth-bridge --example timing --release -- [samples]`
//!
//! These are host-OS numbers. They are not link measurements and are not
//! hardware figures (see docs/timing-and-transports.md).

use std::time::{Duration, Instant};

use tpt_tachyon_core::cell::CellSize;
use tpt_tachyon_core::session::{
    ClockMode, FastPathContract, Profile, SecurityMode, DEFAULT_VC_RELIABILITY,
};
use tpt_tachyon_core::version::ProtocolVersion;
use tpt_tachyon_eth_bridge::Bridge;

fn contract(clock: ClockMode) -> FastPathContract {
    FastPathContract {
        version: ProtocolVersion::CURRENT,
        opcodes: Profile::Stream.allowed_opcodes(),
        cell_size_set: CellSize::B256.set_bit() | CellSize::B64.set_bit(),
        cell_size: CellSize::B256,
        vc_reliability: DEFAULT_VC_RELIABILITY,
        lane_count: 1,
        lane_rate_mbps: 25_000,
        retry_limit: 0,
        reorder_window: 16,
        security: SecurityMode::Plain,
        clock,
        profile: Profile::Stream,
    }
}

fn percentile(sorted: &[f64], p: f64) -> f64 {
    let idx = ((sorted.len() - 1) as f64 * p).round() as usize;
    sorted[idx]
}

fn report(name: &str, mut v: Vec<f64>) {
    v.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    println!(
        "{name:<28} n={:<5} median {:>9.1} µs   p99 {:>9.1} µs   max {:>9.1} µs",
        v.len(),
        percentile(&v, 0.5),
        percentile(&v, 0.99),
        v.last().copied().unwrap_or(0.0)
    );
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let samples: usize = std::env::args()
        .nth(1)
        .and_then(|s| s.parse().ok())
        .unwrap_or(500);

    // 1. Sleep overshoot.
    let mut overshoot = Vec::with_capacity(samples);
    for _ in 0..samples {
        let t = Instant::now();
        std::thread::sleep(Duration::from_micros(200));
        overshoot.push(t.elapsed().as_secs_f64() * 1e6 - 200.0);
    }
    report("sleep(200 µs) overshoot", overshoot);

    // 2. Loopback round trip for a one-cell message.
    let mut a = Bridge::bind_loopback(1, contract(ClockMode::Master))?;
    let mut b = Bridge::bind_loopback(1, contract(ClockMode::Follower))?;
    a.connect(b.local_addrs()?)?;
    b.connect(a.local_addrs()?)?;
    let echo = std::thread::spawn(move || -> Result<(), String> {
        b.handshake(Duration::from_secs(5))
            .map_err(|e| format!("{e:?}"))?;
        for _ in 0..samples {
            let (vc, msg) = b
                .recv_timeout(Duration::from_secs(5))
                .map_err(|e| format!("{e:?}"))?;
            b.send(vc, &msg).map_err(|e| format!("{e:?}"))?;
        }
        // Keep polling briefly so the last credit return is not stranded.
        for _ in 0..100 {
            let _ = b.poll();
            std::thread::sleep(Duration::from_micros(200));
        }
        Ok(())
    });
    a.handshake(Duration::from_secs(5))?;
    let payload = [0x5Au8; 64];
    let mut rtt = Vec::with_capacity(samples);
    for _ in 0..samples {
        let t = Instant::now();
        a.send(0, &payload)?;
        let (_vc, back) = a.recv_timeout(Duration::from_secs(5))?;
        rtt.push(t.elapsed().as_secs_f64() * 1e6);
        assert_eq!(back, payload);
    }
    echo.join()
        .map_err(|_| "echo thread panicked".to_string())??;
    report("loopback round trip, 1 cell", rtt);
    Ok(())
}
