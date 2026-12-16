// SPDX-License-Identifier: MIT OR Apache-2.0
//! `tachyon-trace`: capture, filter and inspect simulator traces (draft v1
//! format, see tpt_tachyon_sim::trace).
//!
//! Usage:
//!   tachyon-trace capture --workload NAME [--duration DUR] [--config FILE] --out FILE
//!   tachyon-trace inspect FILE
//!   tachyon-trace filter FILE [--vc N] [--event NAME]

use std::process::ExitCode;

use tpt_tachyon_sim::trace::{self, TraceKind};
use tpt_tachyon_sim::{parse_duration_ns, run_workload, LinkConfig, Workload};

const DEFAULT_CONFIG: &str = include_str!("../../../configs/four-lane-dock.yaml");

fn flag<'a>(args: &'a [String], name: &str) -> Option<&'a str> {
    args.iter()
        .position(|a| a == name)
        .and_then(|i| args.get(i + 1))
        .map(String::as_str)
}

fn fail(msg: &str) -> ExitCode {
    eprintln!("error: {msg}");
    ExitCode::from(1)
}

fn usage() -> ExitCode {
    eprintln!("usage: tachyon-trace capture|inspect|filter ...");
    ExitCode::from(2)
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some(cmd) = args.first().cloned() else {
        return usage();
    };
    let rest = &args[1..];
    match cmd.as_str() {
        "capture" => {
            let Some(w) = flag(rest, "--workload").and_then(Workload::parse) else {
                return fail("--workload NAME is required");
            };
            let Some(out) = flag(rest, "--out") else {
                return fail("--out FILE is required");
            };
            let duration = flag(rest, "--duration")
                .and_then(parse_duration_ns)
                .unwrap_or(1_000_000);
            let text = match flag(rest, "--config") {
                Some(p) => match std::fs::read_to_string(p) {
                    Ok(t) => t,
                    Err(e) => return fail(&format!("cannot read {p}: {e}")),
                },
                None => DEFAULT_CONFIG.to_string(),
            };
            let cfg = match LinkConfig::from_yaml(&text) {
                Ok(c) => c,
                Err(e) => return fail(&e),
            };
            match run_workload(&cfg, w, None, duration, true) {
                Ok((_, events)) => match std::fs::write(out, trace::format(&events)) {
                    Ok(()) => {
                        println!("wrote {} records to {out}", events.len());
                        ExitCode::SUCCESS
                    }
                    Err(e) => fail(&format!("cannot write {out}: {e}")),
                },
                Err(e) => fail(&e),
            }
        }
        "inspect" | "filter" => {
            let Some(path) = rest.first() else {
                return usage();
            };
            let text = match std::fs::read_to_string(path) {
                Ok(t) => t,
                Err(e) => return fail(&format!("cannot read {path}: {e}")),
            };
            let events = match trace::parse(&text) {
                Ok(e) => e,
                Err(e) => return fail(&e),
            };
            if cmd == "inspect" {
                let mut counts = [0u64; 7];
                for e in &events {
                    let i = match e.kind {
                        TraceKind::Tx => 0,
                        TraceKind::Rx => 1,
                        TraceKind::Lost => 2,
                        TraceKind::Corrupt => 3,
                        TraceKind::Retry => 4,
                        TraceKind::Fail => 5,
                        TraceKind::Deliver => 6,
                    };
                    counts[i] += 1;
                }
                let span = events.iter().map(|e| e.t_ns).max().unwrap_or(0);
                println!("records: {}  span: {} ns", events.len(), span);
                for (name, c) in ["TX", "RX", "LOST", "CORRUPT", "RETRY", "FAIL", "DELIVER"]
                    .iter()
                    .zip(counts)
                {
                    println!("  {name:<8} {c}");
                }
                ExitCode::SUCCESS
            } else {
                let vc: Option<u8> = flag(rest, "--vc").and_then(|v| v.parse().ok());
                let ev: Option<TraceKind> = flag(rest, "--event").and_then(TraceKind::from_name);
                for e in events
                    .iter()
                    .filter(|e| vc.is_none_or(|v| v == e.vc))
                    .filter(|e| ev.is_none_or(|k| k == e.kind))
                {
                    println!(
                        "{} {} {} {} {} {}",
                        e.t_ns,
                        e.lane,
                        e.vc,
                        e.seq,
                        e.attempt,
                        e.kind.name()
                    );
                }
                ExitCode::SUCCESS
            }
        }
        _ => usage(),
    }
}
