// SPDX-License-Identifier: MIT OR Apache-2.0
//! Trace format v1. The specification is in `docs/trace-format.md`.
//!
//! Text, one record per line, after a header line:
//! `# TACHYON-TRACE v1 source=sim`
//! Record: `t_ns lane vc seq attempt event`, where `event` is one of
//! `TX RX LOST CORRUPT RETRY FAIL DELIVER`.

use std::fmt::Write as _;

/// Header line written at the top of every trace.
pub const HEADER: &str = "# TACHYON-TRACE v1 source=sim";

/// Event kinds recorded in a trace.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TraceKind {
    /// Cell transmitted.
    Tx,
    /// Cell arrived at the receiver.
    Rx,
    /// Cell lost in the channel or on a failed lane.
    Lost,
    /// Cell arrived with a bit error.
    Corrupt,
    /// Cell scheduled for retransmission.
    Retry,
    /// Cell abandoned after its retry budget.
    Fail,
    /// Cell delivered to the transaction layer.
    Deliver,
}

impl TraceKind {
    /// Wire name.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            TraceKind::Tx => "TX",
            TraceKind::Rx => "RX",
            TraceKind::Lost => "LOST",
            TraceKind::Corrupt => "CORRUPT",
            TraceKind::Retry => "RETRY",
            TraceKind::Fail => "FAIL",
            TraceKind::Deliver => "DELIVER",
        }
    }

    /// Parses a wire name.
    #[must_use]
    pub fn from_name(s: &str) -> Option<Self> {
        Some(match s {
            "TX" => TraceKind::Tx,
            "RX" => TraceKind::Rx,
            "LOST" => TraceKind::Lost,
            "CORRUPT" => TraceKind::Corrupt,
            "RETRY" => TraceKind::Retry,
            "FAIL" => TraceKind::Fail,
            "DELIVER" => TraceKind::Deliver,
            _ => return None,
        })
    }
}

/// One trace record.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TraceEvent {
    /// Simulated time, ns.
    pub t_ns: u64,
    /// Lane used.
    pub lane: u8,
    /// Virtual channel.
    pub vc: u8,
    /// Per-VC sequence number.
    pub seq: u32,
    /// Transmission attempt (0 = original).
    pub attempt: u8,
    /// What happened.
    pub kind: TraceKind,
}

/// Serialises events to the draft trace format.
#[must_use]
pub fn format(events: &[TraceEvent]) -> String {
    let mut out = String::with_capacity(HEADER.len() + 1 + events.len() * 32);
    out.push_str(HEADER);
    out.push('\n');
    for e in events {
        let _ = writeln!(
            out,
            "{} {} {} {} {} {}",
            e.t_ns,
            e.lane,
            e.vc,
            e.seq,
            e.attempt,
            e.kind.name()
        );
    }
    out
}

/// Largest lane index in a v1 trace (lanes 0..=7).
pub const MAX_LANE_INDEX: u8 = 7;
/// Largest virtual channel in a v1 trace (VCs 0..=15).
pub const MAX_VC_INDEX: u8 = 15;

/// Parses a trace produced by [`format`](fn@format). Accepts only the v1
/// format in `docs/trace-format.md`: the header must come first, and the
/// version and source must match. Comment lines after the header are skipped.
///
/// # Errors
/// Returns the 1-based line number and reason for the first bad line.
pub fn parse(text: &str) -> Result<Vec<TraceEvent>, String> {
    let mut lines = text
        .lines()
        .enumerate()
        .filter(|(_, l)| !l.trim().is_empty());
    let Some((hn, first)) = lines.next() else {
        return Err("empty trace: missing header".to_string());
    };
    check_header(first.trim()).map_err(|e| format!("line {}: {e}", hn + 1))?;

    let mut events = Vec::new();
    for (i, line) in lines {
        let n = i + 1;
        let line = line.trim();
        if line.starts_with('#') {
            continue;
        }
        let f: Vec<&str> = line.split_whitespace().collect();
        if f.len() != 6 {
            return Err(format!("line {n}: expected 6 fields, got {}", f.len()));
        }
        let bad = |what: &str| format!("line {n}: bad {what}");
        let lane: u8 = f[1].parse().map_err(|_| bad("lane"))?;
        if lane > MAX_LANE_INDEX {
            return Err(format!("line {n}: lane {lane} out of range 0..=7"));
        }
        let vc: u8 = f[2].parse().map_err(|_| bad("vc"))?;
        if vc > MAX_VC_INDEX {
            return Err(format!("line {n}: vc {vc} out of range 0..=15"));
        }
        events.push(TraceEvent {
            t_ns: f[0].parse().map_err(|_| bad("time"))?,
            lane,
            vc,
            seq: f[3].parse().map_err(|_| bad("seq"))?,
            attempt: f[4].parse().map_err(|_| bad("attempt"))?,
            kind: TraceKind::from_name(f[5]).ok_or_else(|| bad("event"))?,
        });
    }
    Ok(events)
}

/// Checks the v1 header line: `# TACHYON-TRACE v1 source=sim`.
fn check_header(line: &str) -> Result<(), String> {
    let f: Vec<&str> = line.split_whitespace().collect();
    match f.as_slice() {
        ["#", "TACHYON-TRACE", "v1", "source=sim"] => Ok(()),
        ["#", "TACHYON-TRACE", version, ..] if *version != "v1" => {
            Err(format!("unsupported trace version {version}, expected v1"))
        }
        _ => Err(format!("missing or invalid header, expected `{HEADER}`")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip() {
        let ev = [
            TraceEvent {
                t_ns: 10,
                lane: 1,
                vc: 2,
                seq: 3,
                attempt: 0,
                kind: TraceKind::Tx,
            },
            TraceEvent {
                t_ns: 900,
                lane: 1,
                vc: 2,
                seq: 3,
                attempt: 1,
                kind: TraceKind::Retry,
            },
        ];
        assert_eq!(parse(&format(&ev)), Ok(ev.to_vec()));
    }

    #[test]
    fn rejects_bad_lines() {
        assert!(parse(&format!("{HEADER}\n1 2 3\n")).is_err());
        assert!(parse(&format!("{HEADER}\n1 0 0 0 0 BOGUS\n")).is_err());
    }

    #[test]
    fn requires_the_v1_header_first() {
        assert!(parse("").is_err());
        assert!(parse("0 0 0 0 0 TX\n").is_err(), "no header");
        assert!(
            parse("# TACHYON-TRACE v2 source=sim\n").is_err(),
            "unknown version"
        );
        assert!(
            parse("# TACHYON-TRACE v1 source=hw\n").is_err(),
            "unknown source"
        );
        assert!(parse(&format!("{HEADER}\n")).unwrap().is_empty());
    }

    #[test]
    fn rejects_out_of_range_lane_and_vc() {
        let lane8 = format!("{HEADER}\n5 8 0 0 0 TX\n");
        let vc16 = format!("{HEADER}\n5 0 16 0 0 TX\n");
        assert!(parse(&lane8).unwrap_err().contains("lane 8"));
        assert!(parse(&vc16).unwrap_err().contains("vc 16"));
        assert!(parse(&format!("{HEADER}\n5 7 15 0 0 TX\n")).is_ok());
    }

    #[test]
    fn comment_lines_after_the_header_are_skipped() {
        let text = format!("{HEADER}\n# note\n1 0 0 0 0 TX\n");
        assert_eq!(parse(&text).unwrap().len(), 1);
    }
}
