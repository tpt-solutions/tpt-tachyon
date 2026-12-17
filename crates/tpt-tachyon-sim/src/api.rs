// SPDX-License-Identifier: MIT OR Apache-2.0
//! High-level entry points used by the CLI tools: named workloads, latency
//! benchmarks and DMA transfers, plus argument parsers.

use tpt_tachyon_core::session::ReliabilityMode;

use crate::channel::Faults;
use crate::config::LinkConfig;
use crate::engine::{simulate, Message, Outcome};
use crate::metrics::Report;
use crate::trace::TraceEvent;
use crate::workload::{plan, Workload};

/// Upper bound on simulated messages in a latency benchmark.
pub const MAX_BENCH_MESSAGES: u64 = 100_000;

fn rel_label(rel: Option<ReliabilityMode>, natural: &str) -> String {
    match rel {
        Some(r) => format!("{r:?}"),
        None => natural.to_string(),
    }
}

/// Parses `R0`..`R4` (case-insensitive).
#[must_use]
pub fn parse_reliability(s: &str) -> Option<ReliabilityMode> {
    Some(match s.to_ascii_uppercase().as_str() {
        "R0" => ReliabilityMode::R0,
        "R1" => ReliabilityMode::R1,
        "R2" => ReliabilityMode::R2,
        "R3" => ReliabilityMode::R3,
        "R4" => ReliabilityMode::R4,
        _ => return None,
    })
}

/// Parses sizes such as `256B`, `64KB`, `256MB`, `1GB` (binary multiples).
#[must_use]
pub fn parse_size_bytes(s: &str) -> Option<u64> {
    let t = s.trim().to_ascii_uppercase();
    let (num, mult) = if let Some(n) = t.strip_suffix("GB") {
        (n, 1u64 << 30)
    } else if let Some(n) = t.strip_suffix("MB") {
        (n, 1u64 << 20)
    } else if let Some(n) = t.strip_suffix("KB") {
        (n, 1u64 << 10)
    } else if let Some(n) = t.strip_suffix('B') {
        (n, 1)
    } else {
        (t.as_str(), 1)
    };
    num.trim()
        .parse::<u64>()
        .ok()
        .and_then(|v| v.checked_mul(mult))
}

/// Parses durations such as `500us`, `10ms`, `60s` into nanoseconds.
#[must_use]
pub fn parse_duration_ns(s: &str) -> Option<u64> {
    let t = s.trim();
    let (num, mult) = if let Some(n) = t.strip_suffix("ms") {
        (n, 1_000_000u64)
    } else if let Some(n) = t.strip_suffix("us") {
        (n, 1_000)
    } else if let Some(n) = t.strip_suffix("ns") {
        (n, 1)
    } else {
        (t.strip_suffix('s')?, 1_000_000_000)
    };
    num.trim()
        .parse::<u64>()
        .ok()
        .and_then(|v| v.checked_mul(mult))
}

fn finish(
    name: &str,
    cfg: &LinkConfig,
    payload: String,
    rel_text: String,
    faults: &Faults,
    out: Outcome,
) -> (Report, Vec<TraceEvent>) {
    let active = (0..cfg.lanes)
        .filter(|l| !faults.failed_by(*l, out.last_done_ns))
        .count() as u8;
    let report = Report::from_outcome(name, &cfg.name, payload, rel_text, &out, active);
    (report, out.trace)
}

/// Runs a named workload for `duration_ns`.
///
/// # Errors
/// Returns a message for invalid configuration.
pub fn run_workload(
    cfg: &LinkConfig,
    workload: Workload,
    rel: Option<ReliabilityMode>,
    duration_ns: u64,
    record_trace: bool,
) -> Result<(Report, Vec<TraceEvent>), String> {
    let p = plan(workload, cfg, rel, duration_ns);
    let n = p.messages.len();
    let natural = match workload {
        Workload::NvmeRandomRead => "R3",
        Workload::VideoStream => "R1",
        _ => "R2",
    };
    let out = simulate(cfg, &p.faults, &p.messages, record_trace)?;
    let bytes = p.messages.first().map(|m| m.bytes).unwrap_or(0);
    let payload = format!("{} B", bytes);
    Ok(finish(
        workload.name(),
        cfg,
        format!("{payload} x {n}"),
        rel_label(rel, natural),
        &p.faults,
        out,
    ))
}

/// Latency benchmark: `payload` bytes every 10 us, capped at [`MAX_BENCH_MESSAGES`].
///
/// # Errors
/// Returns a message for invalid configuration or zero payload.
pub fn run_latency(
    cfg: &LinkConfig,
    payload: u64,
    duration_ns: u64,
    rel: ReliabilityMode,
) -> Result<(Report, Vec<TraceEvent>), String> {
    if payload == 0 {
        return Err("payload must be non-zero".to_string());
    }
    let interval = 10_000u64;
    let count = (duration_ns / interval).clamp(1, MAX_BENCH_MESSAGES);
    let messages: Vec<Message> = (0..count)
        .map(|i| Message {
            issue_ns: i * interval,
            bytes: payload,
            vc: 2,
            rel,
            completion_extra_ns: 0,
        })
        .collect();
    let faults = Faults::none();
    let out = simulate(cfg, &faults, &messages, false)?;
    let payload_text = format!("{payload} B x {count}");
    Ok(finish(
        "latency",
        cfg,
        payload_text,
        format!("{rel:?}"),
        &faults,
        out,
    ))
}

/// DMA benchmark: one transfer of `bytes` on VC 2 in mode `rel`.
///
/// # Errors
/// Returns a message for invalid configuration or zero size.
pub fn run_dma(
    cfg: &LinkConfig,
    bytes: u64,
    rel: ReliabilityMode,
) -> Result<(Report, Vec<TraceEvent>), String> {
    if bytes == 0 {
        return Err("size must be non-zero".to_string());
    }
    let messages = [Message {
        issue_ns: 0,
        bytes,
        vc: 2,
        rel,
        completion_extra_ns: 0,
    }];
    let faults = Faults::none();
    let out = simulate(cfg, &faults, &messages, false)?;
    Ok(finish(
        "dma",
        cfg,
        format!("{bytes} B x 1"),
        format!("{rel:?}"),
        &faults,
        out,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_sizes_and_durations() {
        assert_eq!(parse_size_bytes("256MB"), Some(256 << 20));
        assert_eq!(parse_size_bytes("256B"), Some(256));
        assert_eq!(parse_size_bytes("64kb"), Some(64 << 10));
        assert_eq!(parse_size_bytes("abc"), None);
        assert_eq!(parse_duration_ns("60s"), Some(60_000_000_000));
        assert_eq!(parse_duration_ns("10ms"), Some(10_000_000));
        assert_eq!(parse_duration_ns("5"), None);
        assert_eq!(parse_reliability("r2"), Some(ReliabilityMode::R2));
        assert_eq!(parse_reliability("R9"), None);
        assert_eq!(parse_size_bytes("1GB"), Some(1 << 30));
        assert_eq!(parse_size_bytes(""), None);
        assert_eq!(parse_duration_ns("10xs"), None);
    }

    #[test]
    fn zero_sizes_are_rejected() {
        let cfg = LinkConfig::default();
        assert!(run_latency(&cfg, 0, 1_000_000, ReliabilityMode::R2).is_err());
        assert!(run_dma(&cfg, 0, ReliabilityMode::R2).is_err());
    }

    #[test]
    fn latency_message_count_is_capped() {
        let cfg = LinkConfig::default();
        let (report, _) = run_latency(&cfg, 256, u64::MAX, ReliabilityMode::R2).expect("runs");
        assert!(report.render().contains("x 100000"));
    }

    #[test]
    fn dma_transfer_reports_its_size() {
        let cfg = LinkConfig::default();
        let (report, _) = run_dma(&cfg, 4096, ReliabilityMode::R2).expect("runs");
        assert!(report.render().contains("4096 B x 1"));
    }
}
