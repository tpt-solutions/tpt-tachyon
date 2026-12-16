// SPDX-License-Identifier: MIT OR Apache-2.0
//! `tachyon-bench`: reproducible benchmarks over the simulator (spec §31).
//!
//! Every result is a simulation result (`Source: sim`). Hardware benchmarks
//! need the Phase 1 runtime and are not available here.
//!
//! Usage:
//!   tachyon-bench latency --payload 256B --duration 60s [--reliability R2] [--config FILE]
//!   tachyon-bench throughput [--duration 10ms] [--reliability R2] [--config FILE]
//!   tachyon-bench dma --size 256MB [--reliability R2] [--config FILE]

use std::process::ExitCode;

use tpt_tachyon_sim::{
    parse_duration_ns, parse_reliability, parse_size_bytes, run_dma, run_latency, run_workload,
    LinkConfig, Workload,
};

/// Pinned default configuration, compiled in so results are reproducible.
const DEFAULT_CONFIG: &str = include_str!("../../../configs/four-lane-dock.yaml");

fn usage() -> ExitCode {
    eprintln!(
        "usage:\n  tachyon-bench latency --payload SIZE --duration DUR [--reliability R0..R4] [--config FILE]\n  tachyon-bench throughput [--duration DUR] [--reliability R0..R4] [--config FILE]\n  tachyon-bench dma --size SIZE [--reliability R0..R4] [--config FILE]"
    );
    ExitCode::from(2)
}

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

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some(cmd) = args.first().cloned() else {
        return usage();
    };
    let rest = &args[1..];

    let text = match flag(rest, "--config") {
        Some(path) => match std::fs::read_to_string(path) {
            Ok(t) => t,
            Err(e) => return fail(&format!("cannot read {path}: {e}")),
        },
        None => DEFAULT_CONFIG.to_string(),
    };
    let cfg = match LinkConfig::from_yaml(&text) {
        Ok(c) => c,
        Err(e) => return fail(&e),
    };
    let rel = match flag(rest, "--reliability") {
        Some(v) => match parse_reliability(v) {
            Some(r) => Some(r),
            None => return fail(&format!("unknown reliability {v}")),
        },
        None => None,
    };

    let result = match cmd.as_str() {
        "latency" => {
            let Some(payload) = flag(rest, "--payload").and_then(parse_size_bytes) else {
                return fail("--payload SIZE is required (e.g. 256B)");
            };
            let Some(duration) = flag(rest, "--duration").and_then(parse_duration_ns) else {
                return fail("--duration DUR is required (e.g. 60s)");
            };
            let rel = rel.unwrap_or(tpt_tachyon_sim::parse_reliability("R2").expect("R2 parses"));
            run_latency(&cfg, payload, duration, rel)
        }
        "throughput" => {
            let duration = flag(rest, "--duration")
                .and_then(parse_duration_ns)
                .unwrap_or(10_000_000);
            run_workload(&cfg, Workload::AiTensor, rel, duration, false)
        }
        "dma" => {
            let Some(size) = flag(rest, "--size").and_then(parse_size_bytes) else {
                return fail("--size SIZE is required (e.g. 256MB)");
            };
            let rel = rel.unwrap_or(tpt_tachyon_sim::parse_reliability("R2").expect("R2 parses"));
            run_dma(&cfg, size, rel)
        }
        _ => return usage(),
    };
    match result {
        Ok((report, _)) => {
            print!("{}", report.render());
            ExitCode::SUCCESS
        }
        Err(e) => fail(&e),
    }
}
