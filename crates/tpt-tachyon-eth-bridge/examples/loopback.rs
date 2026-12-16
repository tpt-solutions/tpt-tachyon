// SPDX-License-Identifier: MIT OR Apache-2.0
//! Two bridges on loopback: handshake, then send messages over four lanes.
//!
//! Run: `cargo run -p tpt-tachyon-eth-bridge --example loopback -- 200 4096`
//! (arguments: message count, bytes per message)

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
        cell_size_set: CellSize::B256.set_bit(),
        cell_size: CellSize::B256,
        vc_reliability: DEFAULT_VC_RELIABILITY,
        lane_count: 4,
        lane_rate_mbps: 25_000,
        retry_limit: 0,
        reorder_window: 16,
        security: SecurityMode::Plain,
        clock,
        profile: Profile::Stream,
    }
}

fn main() {
    let mut args = std::env::args().skip(1);
    let count: usize = args.next().and_then(|v| v.parse().ok()).unwrap_or(200);
    let bytes: usize = args.next().and_then(|v| v.parse().ok()).unwrap_or(4096);

    let mut host = Bridge::bind_loopback(4, contract(ClockMode::Master)).expect("bind host");
    let mut dev = Bridge::bind_loopback(4, contract(ClockMode::Follower)).expect("bind device");
    host.connect(dev.local_addrs().expect("addrs"))
        .expect("connect host");
    dev.connect(host.local_addrs().expect("addrs"))
        .expect("connect device");

    let receiver = std::thread::spawn(move || {
        dev.handshake(Duration::from_secs(5))
            .expect("device handshake");
        let start = Instant::now();
        let mut total = 0usize;
        for _ in 0..count {
            let (_vc, msg) = dev.recv_timeout(Duration::from_secs(30)).expect("message");
            total += msg.len();
        }
        (total, start.elapsed(), dev.stats())
    });

    let agreed = host
        .handshake(Duration::from_secs(5))
        .expect("host handshake");
    println!(
        "agreed: {} lanes, {} B cells, reorder window {}",
        agreed.lane_count,
        agreed.cell_size.bytes(),
        agreed.reorder_window
    );
    let payload = vec![0xA5u8; bytes];
    let start = Instant::now();
    for i in 0..count {
        host.send(if i % 4 == 0 { 0 } else { 2 }, &payload)
            .expect("send");
    }
    let send_time = start.elapsed();
    let (total, recv_time, dev_stats) = receiver.join().expect("receiver thread");
    let mb = total as f64 / 1e6;
    println!("sent {count} messages x {bytes} B in {send_time:?}");
    println!(
        "received {mb:.2} MB in {recv_time:?} ({:.1} MB/s)",
        mb / recv_time.as_secs_f64().max(1e-9)
    );
    println!("device stats: {dev_stats:?}");
    println!("host stats:   {:?}", host.stats());
    println!("Source: real UDP on loopback (not a radio measurement)");
}
