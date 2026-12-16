// SPDX-License-Identifier: MIT OR Apache-2.0
//! `tpt-tachyon-sim` command-line entry point (spec §23).
//!
//! Usage:
//!   tpt-tachyon-sim run <config.yaml> [--workload NAME] [--reliability R0..R4]
//!               [--duration 10ms] [--trace FILE]
//!   tpt-tachyon-sim list-workloads
//!   tpt-tachyon-sim phy-profiles

use std::process::ExitCode;

use tpt_tachyon_sim::phy::PhyProfile;
use tpt_tachyon_sim::{
    parse_duration_ns, parse_reliability, run_workload, trace, LinkConfig, Workload,
};

fn usage() -> ExitCode {
    eprintln!(
        "usage:\n  tpt-tachyon-sim run <config.yaml> [--workload NAME] [--reliability R0..R4] [--duration 10ms] [--trace FILE]\n  tpt-tachyon-sim report <config.yaml> --out FILE.html [--duration 10ms]\n  tpt-tachyon-sim list-workloads\n  tpt-tachyon-sim phy-profiles"
    );
    ExitCode::from(2)
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("list-workloads") => {
            for w in Workload::ALL {
                println!("{}", w.name());
            }
            ExitCode::SUCCESS
        }
        Some("phy-profiles") => {
            for p in PhyProfile::ALL {
                let state = if p.implemented() {
                    "implemented"
                } else {
                    "not implemented"
                };
                println!("{:<12} {state}", p.name());
            }
            ExitCode::SUCCESS
        }
        Some("run") => run(&args[1..]),
        Some("report") => report(&args[1..]),
        _ => usage(),
    }
}

fn run(args: &[String]) -> ExitCode {
    let Some(path) = args.first() else {
        return usage();
    };
    let mut workload: Option<Workload> = None;
    let mut rel = None;
    let mut duration = 10_000_000u64;
    let mut trace_path: Option<String> = None;
    let mut i = 1;
    while i < args.len() {
        let value = args.get(i + 1).cloned();
        match (args[i].as_str(), value) {
            ("--workload", Some(v)) => match Workload::parse(&v) {
                Some(w) => workload = Some(w),
                None => return fail(&format!("unknown workload {v}")),
            },
            ("--reliability", Some(v)) => match parse_reliability(&v) {
                Some(r) => rel = Some(r),
                None => return fail(&format!("unknown reliability {v}")),
            },
            ("--duration", Some(v)) => match parse_duration_ns(&v) {
                Some(d) => duration = d,
                None => return fail(&format!("bad duration {v}")),
            },
            ("--trace", Some(v)) => trace_path = Some(v),
            _ => return usage(),
        }
        i += 2;
    }

    let text = match std::fs::read_to_string(path) {
        Ok(t) => t,
        Err(e) => return fail(&format!("cannot read {path}: {e}")),
    };
    let cfg = match LinkConfig::from_yaml(&text) {
        Ok(c) => c,
        Err(e) => return fail(&e),
    };
    let list: Vec<Workload> = match workload {
        Some(w) => vec![w],
        None => Workload::ALL.to_vec(),
    };
    let want_trace = trace_path.is_some();
    let mut all_events = Vec::new();
    for w in list {
        match run_workload(&cfg, w, rel, duration, want_trace) {
            Ok((report, events)) => {
                print!("{}", report.render());
                println!();
                all_events.extend(events);
            }
            Err(e) => return fail(&e),
        }
    }
    if let Some(p) = trace_path {
        if let Err(e) = std::fs::write(&p, trace::format(&all_events)) {
            return fail(&format!("cannot write {p}: {e}"));
        }
        eprintln!("trace written: {p} ({} records)", all_events.len());
    }
    ExitCode::SUCCESS
}

/// `report <config> --out FILE [--duration DUR]`: runs every workload and writes an HTML dashboard.
fn report(args: &[String]) -> ExitCode {
    let Some(path) = args.first() else {
        return usage();
    };
    let mut out = None;
    let mut duration = 10_000_000u64;
    let mut i = 1;
    while i + 1 < args.len() {
        match args[i].as_str() {
            "--out" => out = Some(args[i + 1].clone()),
            "--duration" => match parse_duration_ns(&args[i + 1]) {
                Some(d) => duration = d,
                None => return fail("bad --duration"),
            },
            _ => return usage(),
        }
        i += 2;
    }
    let Some(out) = out else {
        return fail("--out FILE is required");
    };
    let text = match std::fs::read_to_string(path) {
        Ok(t) => t,
        Err(e) => return fail(&format!("cannot read {path}: {e}")),
    };
    let cfg = match LinkConfig::from_yaml(&text) {
        Ok(c) => c,
        Err(e) => return fail(&e),
    };
    let mut reports = Vec::new();
    for w in Workload::ALL {
        match run_workload(&cfg, w, None, duration, false) {
            Ok((r, _)) => reports.push(r),
            Err(e) => return fail(&e),
        }
    }
    let title = format!("Tachyon simulation: {} (sim)", cfg.name);
    let html = tpt_tachyon_sim::metrics::html_dashboard(&title, &reports);
    match std::fs::write(&out, html) {
        Ok(()) => {
            println!("wrote {out}");
            ExitCode::SUCCESS
        }
        Err(e) => fail(&format!("cannot write {out}: {e}")),
    }
}

fn fail(msg: &str) -> ExitCode {
    eprintln!("error: {msg}");
    ExitCode::from(1)
}
