// SPDX-License-Identifier: MIT OR Apache-2.0
//! Deterministic simulator for the Tachyon link (spec §23).
//!
//! Every number this crate produces is a **simulation** result. Reports are
//! tagged `Source: sim` and must not be presented as hardware measurements
//! (spec §26, risk watchlist §30).

#![forbid(unsafe_code)]
#![warn(missing_docs)]

pub mod api;
pub mod channel;
pub mod config;
pub mod engine;
pub mod metrics;
pub mod phy;
pub mod rng;
pub mod trace;
pub mod workload;

pub use api::{
    parse_duration_ns, parse_reliability, parse_size_bytes, run_dma, run_latency, run_workload,
};
pub use config::LinkConfig;
pub use metrics::Report;
pub use workload::Workload;
