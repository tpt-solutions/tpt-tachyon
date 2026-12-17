// SPDX-License-Identifier: MIT OR Apache-2.0
//! `tachyond`: session daemon (Phase 1 prototype).
//!
//! `tachyond serve` sets up a session to a simulated device on loopback, runs a
//! self-test workload on each tick (allocate, write, read back, DMA, free),
//! prints link state and telemetry, and exits. The exit code is 0 when every
//! self-test passed, 1 when one failed, and 2 for usage errors.
//!
//! Not yet: a daemon that stays up and accepts clients, a scheduler loop
//! driven by the superframe plan, and real hardware. See the crate README.

use std::process::ExitCode;
use std::time::{Duration, Instant};

use tpt_tachyon_core::session::Profile;
use tpt_tachyon_runtime::{attach_simulated_device, Host, RuntimeError};

const USAGE: &str = "usage: tachyond serve [--lanes N] [--duration DUR] [--tick DUR] \
[--profile dma|stream] [--key KEY16]";

#[derive(Debug)]
struct ServeArgs {
    lanes: u8,
    duration: Duration,
    tick: Duration,
    profile: Profile,
    key: Option<[u8; 16]>,
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("serve") => match parse_serve(&args[1..]) {
            Ok(a) => match run(&a) {
                Ok(true) => ExitCode::SUCCESS,
                Ok(false) => ExitCode::from(1),
                Err(e) => {
                    eprintln!("tachyond: {e}");
                    ExitCode::from(1)
                }
            },
            Err(e) => {
                eprintln!("tachyond: {e}\n{USAGE}");
                ExitCode::from(2)
            }
        },
        _ => {
            eprintln!("{USAGE}");
            ExitCode::from(2)
        }
    }
}

fn parse_serve(rest: &[String]) -> Result<ServeArgs, String> {
    let mut a = ServeArgs {
        lanes: 4,
        duration: Duration::from_secs(2),
        tick: Duration::from_millis(500),
        profile: Profile::Dma,
        key: None,
    };
    let mut i = 0;
    while i < rest.len() {
        let flag = rest[i].as_str();
        let value = rest
            .get(i + 1)
            .ok_or_else(|| format!("{flag} needs a value"))?;
        match flag {
            "--lanes" => {
                a.lanes = value
                    .parse()
                    .ok()
                    .filter(|n| (1..=8).contains(n))
                    .ok_or("--lanes must be 1..=8")?;
            }
            "--duration" => a.duration = parse_duration(value).ok_or("bad --duration")?,
            "--tick" => a.tick = parse_duration(value).ok_or("bad --tick")?,
            "--profile" => {
                a.profile = match value.as_str() {
                    "dma" => Profile::Dma,
                    "stream" => Profile::Stream,
                    _ => return Err("--profile must be dma or stream".to_string()),
                };
            }
            "--key" => {
                let bytes = value.as_bytes();
                let key: [u8; 16] = bytes
                    .try_into()
                    .map_err(|_| "--key must be exactly 16 bytes".to_string())?;
                a.key = Some(key);
            }
            other => return Err(format!("unknown option {other}")),
        }
        i += 2;
    }
    Ok(a)
}

/// Parses `250ms`, `2s` or `500us`.
fn parse_duration(s: &str) -> Option<Duration> {
    if let Some(n) = s.strip_suffix("ms") {
        return n.parse().ok().map(Duration::from_millis);
    }
    if let Some(n) = s.strip_suffix("us") {
        return n.parse().ok().map(Duration::from_micros);
    }
    if let Some(n) = s.strip_suffix('s') {
        return n.parse().ok().map(Duration::from_secs);
    }
    None
}

/// Runs the session. Returns `Ok(true)` when every self-test passed.
fn run(a: &ServeArgs) -> Result<bool, RuntimeError> {
    let (mut host, device) = attach_simulated_device(a.lanes, a.profile, a.key)?;
    println!(
        "session up: {} lanes, profile {:?}, security {}",
        a.lanes,
        a.profile,
        if a.key.is_some() {
            "auth (placeholder tag, not cryptographic)"
        } else {
            "plain"
        }
    );

    let started = Instant::now();
    let (mut passed, mut failed) = (0u32, 0u32);
    let mut tick = 0u32;
    while started.elapsed() < a.duration {
        tick += 1;
        match self_test(&mut host, tick) {
            Ok(()) => passed += 1,
            Err(e) => {
                failed += 1;
                println!("self-test {tick} failed: {e}");
            }
        }
        print_status(&host, started.elapsed());
        std::thread::sleep(a.tick);
    }

    let dev = device.stop()?;
    println!(
        "done: {passed} self-tests passed, {failed} failed; device handled {} requests \
({} errors), wrote {} B, read {} B, DMA {} B, {} interrupts",
        dev.requests, dev.errors, dev.bytes_written, dev.bytes_read, dev.dma_bytes, dev.interrupts
    );
    Ok(failed == 0 && passed > 0)
}

/// One pass of the workload. Each step checks the device's answer.
fn self_test(host: &mut Host, tick: u32) -> Result<(), RuntimeError> {
    let src = host.alloc(4096)?;
    let dst = host.alloc(4096)?;
    let pattern: Vec<u8> = (0..1024u32)
        .map(|i| (i as u8).wrapping_add(tick as u8))
        .collect();
    host.write(&src, 0, &pattern)?;
    if host.read(&src, 0, 1024)? != pattern {
        return Err(RuntimeError::Protocol("read-back mismatch"));
    }
    if host.dma(&src, 0, &dst, 0, 1024)? != 1024 {
        return Err(RuntimeError::Protocol("DMA moved the wrong byte count"));
    }
    if host.read(&dst, 0, 1024)? != pattern {
        return Err(RuntimeError::Protocol("DMA copy mismatch"));
    }
    host.free(src)?;
    host.free(dst)?;
    Ok(())
}

fn print_status(host: &Host, elapsed: Duration) {
    let bridge = host.bridge();
    let t = bridge.telemetry().snapshot();
    let s = bridge.stats();
    let corrupt = t
        .corrupt_ppm
        .map_or("-".to_string(), |v| format!("{v} ppm"));
    println!(
        "[{:>6.2}s] link {:?} | sent {} | rejected {} | corrupt {} | auth failures {} | replays {} | interrupts {}",
        elapsed.as_secs_f64(),
        bridge.link_state(),
        s.sent,
        s.rejected,
        corrupt,
        s.auth_failures,
        s.replays,
        host.interrupts_seen(),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn parses_serve_options() {
        let a = parse_serve(&args(&[
            "--lanes",
            "2",
            "--duration",
            "3s",
            "--tick",
            "250ms",
            "--profile",
            "stream",
            "--key",
            "0123456789abcdef",
        ]))
        .unwrap();
        assert_eq!(a.lanes, 2);
        assert_eq!(a.duration, Duration::from_secs(3));
        assert_eq!(a.tick, Duration::from_millis(250));
        assert_eq!(a.profile, Profile::Stream);
        assert_eq!(a.key, Some(*b"0123456789abcdef"));
    }

    #[test]
    fn rejects_bad_options() {
        assert!(parse_serve(&args(&["--lanes", "9"])).is_err());
        assert!(parse_serve(&args(&["--key", "short"])).is_err());
        assert!(parse_serve(&args(&["--profile", "pcie"])).is_err());
        assert!(parse_serve(&args(&["--bogus", "1"])).is_err());
        assert!(parse_serve(&args(&["--lanes"])).is_err());
    }

    #[test]
    fn durations_parse_in_three_units() {
        assert_eq!(parse_duration("5ms"), Some(Duration::from_millis(5)));
        assert_eq!(parse_duration("7us"), Some(Duration::from_micros(7)));
        assert_eq!(parse_duration("2s"), Some(Duration::from_secs(2)));
        assert_eq!(parse_duration("2"), None);
    }

    #[test]
    fn self_test_passes_on_a_healthy_session() {
        let (mut host, device) = attach_simulated_device(4, Profile::Dma, None).unwrap();
        self_test(&mut host, 1).unwrap();
        self_test(&mut host, 2).unwrap();
        let stats = device.stop().unwrap();
        assert_eq!(stats.errors, 0);
        assert_eq!(stats.dma_bytes, 2 * 1024);
    }
}
