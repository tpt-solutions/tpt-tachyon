// SPDX-License-Identifier: MIT OR Apache-2.0
//! Control-plane authentication for `auth` mode (spec §21.2).
//!
//! **PLACEHOLDER — NOT CRYPTOGRAPHIC.** This module exists so the control-plane
//! message path and replay logic can be built and tested now. The keyed
//! checksum below detects accidental corruption and naive forgery only. It must
//! be replaced by a real MAC or AEAD in Phase 2 (decision D-11). Do not use it
//! to protect anything in an adversarial setting.

/// Length of a placeholder key in bytes.
pub const KEY_LEN: usize = 16;

/// PLACEHOLDER keyed 64-bit checksum (FNV-1a over key || message, then a
/// SplitMix64 finaliser). Not a MAC. See module docs.
#[must_use]
pub fn placeholder_tag(key: &[u8; KEY_LEN], message: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in key.iter().chain(message.iter()) {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0000_0100_0000_01B3);
    }
    h ^= h >> 30;
    h = h.wrapping_mul(0xBF58_476D_1CE4_E5B9);
    h ^= h >> 27;
    h = h.wrapping_mul(0x94D0_49BB_1331_11EB);
    h ^ (h >> 31)
}

/// Verifies a placeholder tag in constant-shape time (no early exit).
#[must_use]
pub fn verify_placeholder(key: &[u8; KEY_LEN], message: &[u8], tag: u64) -> bool {
    let want = placeholder_tag(key, message);
    let diff = want ^ tag;
    diff == 0
}

/// Replay-protection failures.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReplayError {
    /// Counter already accepted.
    Duplicate,
    /// Counter is older than the 64-entry window.
    TooOld,
}

/// Sliding 64-entry replay window over monotonically increasing counters.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ReplayWindow {
    highest: u64,
    bitmap: u64,
    started: bool,
}

impl ReplayWindow {
    /// Creates an empty window.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            highest: 0,
            bitmap: 0,
            started: false,
        }
    }

    /// Accepts `counter` if it is new and within the window.
    ///
    /// # Errors
    /// [`ReplayError::Duplicate`] or [`ReplayError::TooOld`].
    pub fn accept(&mut self, counter: u64) -> Result<(), ReplayError> {
        if !self.started {
            self.started = true;
            self.highest = counter;
            self.bitmap = 1;
            return Ok(());
        }
        if counter > self.highest {
            let shift = counter - self.highest;
            self.bitmap = if shift >= 64 { 0 } else { self.bitmap << shift };
            self.bitmap |= 1;
            self.highest = counter;
            return Ok(());
        }
        let offset = self.highest - counter;
        if offset >= 64 {
            return Err(ReplayError::TooOld);
        }
        let bit = 1u64 << offset;
        if self.bitmap & bit != 0 {
            return Err(ReplayError::Duplicate);
        }
        self.bitmap |= bit;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const KEY: [u8; KEY_LEN] = *b"placeholder-key!";

    #[test]
    fn tag_verifies_and_detects_change() {
        let t = placeholder_tag(&KEY, b"CREDIT 5 300");
        assert!(verify_placeholder(&KEY, b"CREDIT 5 300", t));
        assert!(!verify_placeholder(&KEY, b"CREDIT 5 301", t));
        assert!(!verify_placeholder(&[0; KEY_LEN], b"CREDIT 5 300", t));
    }

    #[test]
    fn replay_window_rejects_duplicates_and_old_counters() {
        let mut w = ReplayWindow::new();
        assert_eq!(w.accept(10), Ok(()));
        assert_eq!(w.accept(10), Err(ReplayError::Duplicate));
        assert_eq!(w.accept(9), Ok(()));
        assert_eq!(w.accept(9), Err(ReplayError::Duplicate));
        assert_eq!(w.accept(20), Ok(()));
        assert_eq!(w.accept(10), Err(ReplayError::Duplicate));
        assert_eq!(w.accept(100), Ok(()));
        assert_eq!(w.accept(20), Err(ReplayError::TooOld));
    }
}
