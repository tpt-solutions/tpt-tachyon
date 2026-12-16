// SPDX-License-Identifier: MIT OR Apache-2.0
//! Per-virtual-channel credit accounting (spec §16).
//!
//! Invariants (checked by tests and mirrored in formal/invariants):
//! * `0 <= available[vc] <= limit[vc]` at all times.
//! * A data cell is only transmitted after `try_consume` succeeds.

use tpt_tachyon_core::cell::MAX_VC;
use tpt_tachyon_core::error::Error;

/// Number of virtual channels.
pub const NUM_VCS: usize = MAX_VC as usize;

/// Credit-accounting failures.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CreditError {
    /// Not enough credits: the sender must wait.
    Insufficient {
        /// Channel.
        vc: u16,
        /// Credits requested.
        needed: u16,
        /// Credits available.
        available: u16,
    },
    /// A credit return would exceed the channel limit.
    Overflow {
        /// Channel.
        vc: u16,
        /// Channel limit.
        limit: u16,
    },
    /// Channel number out of range.
    InvalidVc(u16),
}

/// Credit state for all virtual channels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CreditTable {
    limit: [u16; NUM_VCS],
    available: [u16; NUM_VCS],
}

impl CreditTable {
    /// Creates a table where every channel starts full at `limit` credits.
    #[must_use]
    pub const fn uniform(limit: u16) -> Self {
        Self {
            limit: [limit; NUM_VCS],
            available: [limit; NUM_VCS],
        }
    }

    /// Creates a table with per-channel limits, all starting full.
    #[must_use]
    pub const fn with_limits(limit: [u16; NUM_VCS]) -> Self {
        Self {
            limit,
            available: limit,
        }
    }

    /// Credits currently available on `vc`.
    ///
    /// # Errors
    /// [`CreditError::InvalidVc`] if `vc` is out of range.
    pub fn available(&self, vc: u16) -> Result<u16, CreditError> {
        let i = Self::index(vc)?;
        Ok(self.available[i])
    }

    /// Consumes `cells` credits on `vc` if enough are available.
    ///
    /// # Errors
    /// [`CreditError::Insufficient`] (state unchanged) or [`CreditError::InvalidVc`].
    pub fn try_consume(&mut self, vc: u16, cells: u16) -> Result<(), CreditError> {
        let i = Self::index(vc)?;
        let available = self.available[i];
        if available < cells {
            return Err(CreditError::Insufficient {
                vc,
                needed: cells,
                available,
            });
        }
        self.available[i] = available - cells;
        Ok(())
    }

    /// Returns `cells` credits on `vc` (receiver drained buffers).
    ///
    /// # Errors
    /// [`CreditError::Overflow`] (state unchanged) if the limit would be exceeded.
    pub fn restore(&mut self, vc: u16, cells: u16) -> Result<(), CreditError> {
        let i = Self::index(vc)?;
        let limit = self.limit[i];
        let next = self.available[i].checked_add(cells).filter(|n| *n <= limit);
        match next {
            Some(n) => {
                self.available[i] = n;
                Ok(())
            }
            None => Err(CreditError::Overflow { vc, limit }),
        }
    }

    fn index(vc: u16) -> Result<usize, CreditError> {
        if vc < MAX_VC {
            Ok(usize::from(vc))
        } else {
            Err(CreditError::InvalidVc(vc))
        }
    }
}

/// Encodes a CREDIT cell body: `vc: u16 LE`, `credits: u16 LE`.
#[must_use]
pub fn encode_credit_body(vc: u16, credits: u16) -> [u8; 4] {
    let v = vc.to_le_bytes();
    let c = credits.to_le_bytes();
    [v[0], v[1], c[0], c[1]]
}

/// Decodes a CREDIT cell body.
///
/// # Errors
/// [`Error::MalformedBody`] if the body is not exactly 4 bytes.
pub fn decode_credit_body(body: &[u8]) -> Result<(u16, u16), Error> {
    if body.len() != 4 {
        return Err(Error::MalformedBody("CREDIT body must be 4 bytes"));
    }
    Ok((
        u16::from_le_bytes([body[0], body[1]]),
        u16::from_le_bytes([body[2], body[3]]),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cannot_send_without_credit() {
        let mut t = CreditTable::uniform(4);
        assert!(t.try_consume(2, 3).is_ok());
        assert_eq!(
            t.try_consume(2, 2),
            Err(CreditError::Insufficient {
                vc: 2,
                needed: 2,
                available: 1
            })
        );
        assert_eq!(t.available(2), Ok(1));
    }

    #[test]
    fn restore_never_exceeds_limit() {
        let mut t = CreditTable::uniform(4);
        t.try_consume(0, 2).unwrap();
        assert!(t.restore(0, 2).is_ok());
        assert_eq!(
            t.restore(0, 1),
            Err(CreditError::Overflow { vc: 0, limit: 4 })
        );
        assert_eq!(t.available(0), Ok(4));
    }

    #[test]
    fn channels_are_independent() {
        let mut t = CreditTable::uniform(2);
        t.try_consume(2, 2).unwrap();
        assert_eq!(t.available(0), Ok(2)); // bulk traffic cannot consume VC0 credits
    }

    #[test]
    fn invalid_vc_rejected() {
        let mut t = CreditTable::uniform(1);
        assert_eq!(t.try_consume(16, 1), Err(CreditError::InvalidVc(16)));
    }

    #[test]
    fn credit_body_roundtrip() {
        let b = encode_credit_body(5, 300);
        assert_eq!(decode_credit_body(&b), Ok((5, 300)));
        assert!(decode_credit_body(&b[..3]).is_err());
    }
}
