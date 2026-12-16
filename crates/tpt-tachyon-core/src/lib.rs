// SPDX-License-Identifier: MIT OR Apache-2.0
//! Core Tachyon wire model: versioned fixed-size cells, opcodes, error codes
//! and the fast-path session contract.
//!
//! This crate is `no_std` and performs no heap allocation. Every parser works
//! on borrowed slices and returns [`error::Error`] instead of panicking.

#![cfg_attr(not(feature = "std"), no_std)]
#![forbid(unsafe_code)]
#![warn(missing_docs)]

pub mod cell;
pub mod crc;
pub mod error;
pub mod opcode;
pub mod session;
pub mod version;

pub use cell::{CellSize, Header};
pub use error::Error;
pub use opcode::{CellType, Opcode};
pub use session::FastPathContract;
pub use version::ProtocolVersion;
