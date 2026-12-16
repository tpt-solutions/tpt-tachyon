// SPDX-License-Identifier: MIT OR Apache-2.0
//! `tachyonctl`: control and status tool (spec §25).
//!
//! Commands that need a live device or the `tachyond` daemon are present for
//! interface stability but exit with status 3 ("not available in this build").
//! Everything else runs against the simulator and labels its output as such.
//!
//! Usage:
//!   tachyonctl link status [--config FILE]
//!   tachyonctl link lanes [--config FILE]
//!   tachyonctl train [--mode directional]
//!   tachyonctl trace --vc N [--show-retries] [--config FILE] [--workload NAME]
//!   tachyonctl bench latency|throughput ... (see tachyon-bench)
//!   tachyonctl discover | pair | profile attach   (not in this build)

use std::process::ExitCode;

use tpt_tachyon_link::training::{step, LinkEvent, LinkState};
use tpt_tachyon_sim::metrics::fmt_ns;
use tpt_tachyon_sim::trace::{self, TraceKind};
use tpt_tachyon_sim::{
    parse_duration_ns, parse_reliability, run_latency, run_workload, LinkConfig, Workload,
};

const DEFAULT_CONFIG: &str = include_str!("../../../configs/four-lane-dock.yaml");

fn flag<'a>(args: &'a [String], name: &str) -> Option<&'a str> {
    args.iter()
        .position(|a| a == name)
        .and_then(|i| args.get(i + 1))
        .map(String::as_str)
}

fn has(args: &[String], name: &str) -> bool {
    args.iter().any(|a| a == name)
}

fn fail(msg: &str) -> ExitCode {
    eprintln!("error: {msg}");
    ExitCode::from(1)
}

fn unavailable(what: &str) -> ExitCode {
    eprintln!(
        "{what}: not available in this build. It needs a live device or the tachyond daemon (Phase 1 / hardware)."
    );
    ExitCode::from(3)
}

fn usage() -> ExitCode {
    eprintln!("usage: tachyonctl link status|lanes | train | trace --vc N [--show-retries] | bench ... | discover | pair | profile attach");
    ExitCode::from(2)
}

fn load_config(rest: &[String]) -> Result<LinkConfig, String> {
    let text = match flag(rest, "--config") {
        Some(p) => std::fs::read_to_string(p).map_err(|e| format!("cannot read {p}: {e}"))?,
        None => DEFAULT_CONFIG.to_string(),
    };
    LinkConfig::from_yaml(&text)
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some(cmd) = args.first().cloned() else {
        return usage();
    };
    let rest = &args[1..];
    match cmd.as_str() {
        "link" => link(rest),
        "train" => train(rest),
        "trace" => trace_cmd(rest),
        "bench" => bench(rest),
        "discover" => unavailable("discover"),
        "pair" => unavailable("pair"),
        "profile" => unavailable("profile attach"),
        _ => usage(),
    }
}

fn link(rest: &[String]) -> ExitCode {
    let cfg = match load_config(rest) {
        Ok(c) => c,
        Err(e) => return fail(&e),
    };
    match rest.first().map(String::as_str) {
        Some("status") => {
            let (lat, _) = match run_latency(
                &cfg,
                256,
                1_000_000,
                tpt_tachyon_sim::parse_reliability("R2").expect("R2"),
            ) {
                Ok(r) => r,
                Err(e) => return fail(&e),
            };
            let (tensor, _) = match run_workload(&cfg, Workload::AiTensor, None, 5_000_000, false) {
                Ok(r) => r,
                Err(e) => return fail(&e),
            };
            let agg = f64::from(cfg.lanes) * cfg.lane_rate_gbps;
            println!("Tachyon Link: active (simulated)");
            println!("Source: sim (not a hardware measurement)");
            println!("Mode: deterministic (slotted, {} ns slots)", cfg.slot_ns);
            println!("Distance (configured): {:.2} m", cfg.distance_m);
            println!("Active lanes: {} / {}", cfg.lanes, cfg.lanes);
            println!("Aggregate rate (raw): {agg:.1} Gbps");
            println!("Median latency (256 B): {}", fmt_ns(lat.median_latency_ns));
            println!("P99 latency (256 B): {}", fmt_ns(lat.p99_latency_ns));
            println!("Retry rate (ai-tensor): {:.4}%", tensor.retry_rate_pct);
            println!("Reliability: R2 (VC 2 default)");
            println!("Clock drift: not modelled in this build");
            ExitCode::SUCCESS
        }
        Some("lanes") => {
            println!("lane  active  skew_ns  rate_gbps");
            for lane in 0..cfg.lanes {
                let skew = cfg
                    .lane_skew_ns
                    .get(usize::from(lane))
                    .copied()
                    .unwrap_or(0);
                println!("{lane:<5} yes     {skew:<8} {:.1}", cfg.lane_rate_gbps);
            }
            println!("(simulated lane set; no hardware probed)");
            ExitCode::SUCCESS
        }
        _ => usage(),
    }
}

fn train(rest: &[String]) -> ExitCode {
    if let Some(mode) = flag(rest, "--mode") {
        if mode != "directional" {
            return fail("only --mode directional is defined");
        }
    }
    let script = [
        LinkEvent::Start,
        LinkEvent::PeerFound,
        LinkEvent::TrainComplete,
        LinkEvent::LaneLoss,
        LinkEvent::LanesRecovered,
        LinkEvent::Reset,
    ];
    let mut state = LinkState::Down;
    println!("training script (simulated state machine, no hardware):");
    for ev in script {
        match step(state, ev) {
            Ok(next) => {
                println!("  {state:?} --{ev:?}--> {next:?}");
                state = next;
            }
            Err(e) => return fail(&format!("{e:?}")),
        }
    }
    ExitCode::SUCCESS
}

fn trace_cmd(rest: &[String]) -> ExitCode {
    let Some(vc) = flag(rest, "--vc").and_then(|v| v.parse::<u8>().ok()) else {
        return fail("--vc N is required");
    };
    let workload = match flag(rest, "--workload") {
        Some(name) => match Workload::parse(name) {
            Some(w) => w,
            None => return fail(&format!("unknown workload {name}")),
        },
        None => Workload::AiTensor,
    };
    let duration = flag(rest, "--duration")
        .and_then(parse_duration_ns)
        .unwrap_or(1_000_000);
    let rel = flag(rest, "--reliability").and_then(parse_reliability);
    let cfg = match load_config(rest) {
        Ok(c) => c,
        Err(e) => return fail(&e),
    };
    let (_, events) = match run_workload(&cfg, workload, rel, duration, true) {
        Ok(r) => r,
        Err(e) => return fail(&e),
    };
    let show_retries = has(rest, "--show-retries");
    let mut shown = 0usize;
    for e in events.iter().filter(|e| e.vc == vc) {
        let keep = if show_retries {
            matches!(
                e.kind,
                TraceKind::Retry | TraceKind::Fail | TraceKind::Lost | TraceKind::Corrupt
            )
        } else {
            true
        };
        if keep {
            println!(
                "{} {} {} {} {} {}",
                e.t_ns,
                e.lane,
                e.vc,
                e.seq,
                e.attempt,
                e.kind.name()
            );
            shown += 1;
        }
    }
    if let Some(out) = flag(rest, "--out") {
        if let Err(e) = std::fs::write(out, trace::format(&events)) {
            return fail(&format!("cannot write {out}: {e}"));
        }
    }
    eprintln!("({shown} records shown for VC {vc}, source: sim)");
    ExitCode::SUCCESS
}

fn bench(rest: &[String]) -> ExitCode {
    let cfg = match load_config(rest) {
        Ok(c) => c,
        Err(e) => return fail(&e),
    };
    match rest.first().map(String::as_str) {
        Some("latency") => {
            let payload = flag(rest, "--payload")
                .and_then(tpt_tachyon_sim::parse_size_bytes)
                .unwrap_or(256);
            let duration = flag(rest, "--duration")
                .and_then(parse_duration_ns)
                .unwrap_or(1_000_000);
            match run_latency(
                &cfg,
                payload,
                duration,
                tpt_tachyon_sim::parse_reliability("R2").expect("R2"),
            ) {
                Ok((r, _)) => {
                    print!("{}", r.render());
                    ExitCode::SUCCESS
                }
                Err(e) => fail(&e),
            }
        }
        Some("throughput") => {
            let duration = flag(rest, "--duration")
                .and_then(parse_duration_ns)
                .unwrap_or(10_000_000);
            match run_workload(&cfg, Workload::AiTensor, None, duration, false) {
                Ok((r, _)) => {
                    print!("{}", r.render());
                    ExitCode::SUCCESS
                }
                Err(e) => fail(&e),
            }
        }
        _ => usage(),
    }
}
