// SPDX-License-Identifier: MIT OR Apache-2.0
//! Reports built from a simulation [`Outcome`]. The report fields follow the
//! list in spec §31 and every report is tagged `Source: sim`.

use std::fmt::Write as _;

use crate::engine::Outcome;

/// Summary of one run.
#[derive(Clone, Debug, PartialEq)]
pub struct Report {
    /// Scenario name (workload or bench name).
    pub workload: String,
    /// Configured link name.
    pub link: String,
    /// Message payload description, e.g. "256 B x 1000 messages".
    pub payload: String,
    /// Active lanes at the end of the run (simulated), and configured lanes.
    pub lanes: (u8, u8),
    /// Cell size, bytes.
    pub cell_bytes: usize,
    /// Reliability mode label.
    pub reliability: String,
    /// Median message latency, ns.
    pub median_latency_ns: u64,
    /// 99th percentile message latency, ns.
    pub p99_latency_ns: u64,
    /// Delivered payload throughput, Gb/s.
    pub throughput_gbps: f64,
    /// Retransmissions.
    pub retries: u64,
    /// Retransmissions as a fraction of transmissions, percent.
    pub retry_rate_pct: f64,
    /// Out-of-order arrivals in unordered modes.
    pub ordering_violations: u64,
    /// Sender stalls waiting for credit.
    pub credit_stalls: u64,
    /// Cells lost and not recovered.
    pub lost_cells: u64,
    /// Cells abandoned after retries.
    pub failed_cells: u64,
    /// Corrupt cells delivered undetected (R0).
    pub corrupt_delivered: u64,
    /// Messages that did not complete.
    pub incomplete_messages: u64,
    /// Mean per-cell component latency, ns: queue, slot, serialization, propagation, retry, reorder.
    pub breakdown_mean_ns: [f64; 6],
    /// Messages measured.
    pub messages: usize,
}

fn percentile(sorted: &[u64], p: u32) -> u64 {
    if sorted.is_empty() {
        return 0;
    }
    let idx = ((sorted.len() - 1) as u64 * u64::from(p) / 100) as usize;
    sorted[idx]
}

impl Report {
    /// Builds a report from a run.
    #[must_use]
    pub fn from_outcome(
        workload: &str,
        link: &str,
        payload: String,
        reliability: String,
        out: &Outcome,
        active_lanes_at_end: u8,
    ) -> Self {
        let mut lat: Vec<u64> = out
            .messages
            .iter()
            .filter(|m| m.complete)
            .map(|m| m.latency_ns)
            .collect();
        if lat.is_empty() {
            lat = out.messages.iter().map(|m| m.latency_ns).collect();
        }
        lat.sort_unstable();
        let s = &out.stats;
        let cells = s.cells.max(1) as f64;
        let b = &s.breakdown;
        let delivered_bytes: u64 = out
            .messages
            .iter()
            .filter(|m| m.complete)
            .map(|m| m.bytes)
            .sum();
        let span = out.last_done_ns.saturating_sub(out.first_issue_ns);
        let throughput = if span == 0 {
            0.0
        } else {
            delivered_bytes as f64 * 8.0 / span as f64
        };
        let tx = s.transmissions.max(1) as f64;
        Self {
            workload: workload.to_string(),
            link: link.to_string(),
            payload,
            lanes: (active_lanes_at_end, out.lanes),
            cell_bytes: out.cell_bytes,
            reliability,
            median_latency_ns: percentile(&lat, 50),
            p99_latency_ns: percentile(&lat, 99),
            throughput_gbps: throughput,
            retries: s.retries,
            retry_rate_pct: s.retries as f64 * 100.0 / tx,
            ordering_violations: s.ordering_violations,
            credit_stalls: s.credit_stalls,
            lost_cells: s.lost_cells,
            failed_cells: s.failed_cells,
            corrupt_delivered: s.corrupt_delivered,
            incomplete_messages: out.messages.iter().filter(|m| !m.complete).count() as u64,
            breakdown_mean_ns: [
                b.queue_ns as f64 / cells,
                b.slot_ns as f64 / cells,
                b.serialization_ns as f64 / cells,
                b.propagation_ns as f64 / cells,
                b.retry_ns as f64 / cells,
                b.reorder_ns as f64 / cells,
            ],
            messages: out.messages.len(),
        }
    }

    /// Human-readable report.
    #[must_use]
    pub fn render(&self) -> String {
        let mut s = String::new();
        let _ = writeln!(s, "Source: sim (not a hardware measurement)");
        let _ = writeln!(s, "Workload: {}", self.workload);
        let _ = writeln!(s, "Link: {}", self.link);
        let _ = writeln!(s, "Payload: {} ({} messages)", self.payload, self.messages);
        let _ = writeln!(s, "Lanes: {} / {}", self.lanes.0, self.lanes.1);
        let _ = writeln!(s, "Cell size: {} B", self.cell_bytes);
        let _ = writeln!(s, "Reliability: {}", self.reliability);
        let _ = writeln!(s, "Median latency: {}", fmt_ns(self.median_latency_ns));
        let _ = writeln!(s, "P99 latency: {}", fmt_ns(self.p99_latency_ns));
        let _ = writeln!(s, "Throughput: {:.2} Gbps", self.throughput_gbps);
        let _ = writeln!(
            s,
            "Retries: {} ({:.4}% of transmissions)",
            self.retries, self.retry_rate_pct
        );
        let _ = writeln!(s, "Ordering violations: {}", self.ordering_violations);
        let _ = writeln!(s, "Credit stalls: {}", self.credit_stalls);
        let _ = writeln!(
            s,
            "Lost cells: {}  Failed cells: {}  Corrupt delivered: {}  Incomplete messages: {}",
            self.lost_cells, self.failed_cells, self.corrupt_delivered, self.incomplete_messages
        );
        let names = [
            "queue",
            "slot",
            "serialization",
            "propagation",
            "retry",
            "reorder",
        ];
        let parts: Vec<String> = names
            .iter()
            .zip(self.breakdown_mean_ns)
            .map(|(n, v)| format!("{n} {v:.1}"))
            .collect();
        let _ = writeln!(s, "Breakdown (mean ns per cell): {}", parts.join(", "));
        s
    }
}

/// Formats nanoseconds with a readable unit.
#[must_use]
pub fn fmt_ns(ns: u64) -> String {
    if ns >= 1_000_000 {
        format!("{:.2} ms", ns as f64 / 1e6)
    } else if ns >= 1_000 {
        format!("{:.2} us", ns as f64 / 1e3)
    } else {
        format!("{ns} ns")
    }
}

/// Renders a self-contained static HTML dashboard for a set of reports. Bars are
/// scaled to the largest value in each column. Every figure is tagged as simulation output.
#[must_use]
pub fn html_dashboard(title: &str, reports: &[Report]) -> String {
    let max_median = reports
        .iter()
        .map(|r| r.median_latency_ns)
        .max()
        .unwrap_or(1)
        .max(1);
    let max_p99 = reports
        .iter()
        .map(|r| r.p99_latency_ns)
        .max()
        .unwrap_or(1)
        .max(1);
    let max_tput = reports
        .iter()
        .map(|r| r.throughput_gbps)
        .fold(0.0f64, f64::max)
        .max(1e-9);
    let mut rows = String::new();
    for r in reports {
        let bar = |v: f64, max: f64, colour: &str| {
            format!(
                "<div class=\"bar\"><span style=\"width:{:.1}%;background:{colour}\"></span></div>",
                v / max * 100.0
            )
        };
        let _ = writeln!(
            rows,
            "<tr><td>{}</td><td>{}</td><td>{}</td><td>{}{}</td><td>{}{}</td><td>{:.2}{}</td><td>{:.4}%</td><td>{}</td><td>{}</td></tr>",
            r.workload,
            r.reliability,
            r.payload,
            fmt_ns(r.median_latency_ns),
            bar(r.median_latency_ns as f64, max_median as f64, "#2b6cb0"),
            fmt_ns(r.p99_latency_ns),
            bar(r.p99_latency_ns as f64, max_p99 as f64, "#805ad5"),
            r.throughput_gbps,
            bar(r.throughput_gbps, max_tput, "#2f855a"),
            r.retry_rate_pct,
            r.ordering_violations,
            r.credit_stalls,
        );
    }
    format!(
        "<!DOCTYPE html>\n<html lang=\"en\"><head><meta charset=\"utf-8\"><title>{title}</title>\n\
<style>body{{font-family:system-ui,sans-serif;margin:24px;color:#1a202c}}\
table{{border-collapse:collapse;width:100%}}th,td{{padding:6px 8px;border-bottom:1px solid #e2e8f0;text-align:left;font-size:14px}}\
.bar{{background:#edf2f7;height:8px;width:140px;margin-top:4px;border-radius:4px;overflow:hidden}}\
.bar span{{display:block;height:100%}}.note{{color:#718096;font-size:13px}}</style></head>\n<body>\n\
<h1>{title}</h1>\n<p class=\"note\">Source: sim. Simulation output, not a hardware measurement. \
Bars are scaled to the largest value in each column.</p>\n<table>\n\
<tr><th>Workload</th><th>Reliability</th><th>Payload</th><th>Median latency</th><th>P99 latency</th>\
<th>Throughput</th><th>Retry rate</th><th>Ordering violations</th><th>Credit stalls</th></tr>\n{rows}</table>\n</body></html>\n"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn percentiles_are_nearest_rank_on_sorted_data() {
        let v: Vec<u64> = (1..=100).collect();
        assert_eq!(percentile(&v, 50), 50);
        assert_eq!(percentile(&v, 99), 99);
        assert_eq!(percentile(&[], 50), 0);
    }

    #[test]
    fn units_format() {
        assert_eq!(fmt_ns(500), "500 ns");
        assert_eq!(fmt_ns(3_800), "3.80 us");
        assert_eq!(fmt_ns(2_000_000), "2.00 ms");
    }
}
