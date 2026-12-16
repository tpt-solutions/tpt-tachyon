// SPDX-License-Identifier: MIT OR Apache-2.0
//! Trace format, draft v1 (finalised in Phase 1).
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

/// Parses a trace produced by [`format`](fn@format).
///
/// # Errors
/// Returns the 1-based line number and reason for the first bad line.
pub fn parse(text: &str) -> Result<Vec<TraceEvent>, String> {
    let mut events = Vec::new();
    for (i, line) in text.lines().enumerate() {
        let n = i + 1;
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let f: Vec<&str> = line.split_whitespace().collect();
        if f.len() != 6 {
            return Err(format!("line {n}: expected 6 fields, got {}", f.len()));
        }
        let bad = |what: &str| format!("line {n}: bad {what}");
        events.push(TraceEvent {
            t_ns: f[0].parse().map_err(|_| bad("time"))?,
            lane: f[1].parse().map_err(|_| bad("lane"))?,
            vc: f[2].parse().map_err(|_| bad("vc"))?,
            seq: f[3].parse().map_err(|_| bad("seq"))?,
            attempt: f[4].parse().map_err(|_| bad("attempt"))?,
            kind: TraceKind::from_name(f[5]).ok_or_else(|| bad("event"))?,
        });
    }
    Ok(events)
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
        assert!(parse("1 2 3\n").is_err());
        assert!(parse("1 0 0 0 0 BOGUS\n").is_err());
    }
}
