// SPDX-License-Identifier: MIT OR Apache-2.0
//! Deterministic link layer (spec §11, §15–17, §21.2).
//!
//! All state is bounded and allocation-free, so the modules here are intended
//! to translate directly into FPGA logic (Phase 2). The crate is `no_std`.

#![no_std]
#![forbid(unsafe_code)]
#![warn(missing_docs)]

pub mod auth;
pub mod clock;
pub mod crc;
pub mod credit;
pub mod fec;
pub mod lane;
pub mod ordering;
pub mod retry;
pub mod scheduler;
pub mod telemetry;
pub mod training;
