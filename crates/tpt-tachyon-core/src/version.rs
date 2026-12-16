// SPDX-License-Identifier: MIT OR Apache-2.0
//! Protocol version and compatibility rules.
//!
//! Wire form is one byte: major in the high nibble, minor in the low nibble.
//! Rules (see docs/spec-decisions.md, D-02):
//! * A receiver accepts a cell only if its major version equals its own.
//! * Within a major version, a receiver accepts cells whose minor version is
//!   less than or equal to its own. Newer-minor cells may carry unknown
//!   semantics and are rejected rather than guessed at.
//! * Sessions negotiate the lower of the two minor versions.

use crate::error::Error;

/// Major.minor protocol version.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ProtocolVersion {
    /// Major version (0..=15). Breaking changes bump this.
    pub major: u8,
    /// Minor version (0..=15). Additive changes bump this.
    pub minor: u8,
}

impl ProtocolVersion {
    /// Version implemented by this crate: v0.1 (Draft v0.1 of the spec).
    pub const CURRENT: Self = Self { major: 0, minor: 1 };

    /// Encodes the version into its one-byte wire form.
    #[must_use]
    pub const fn to_wire(self) -> u8 {
        ((self.major & 0x0F) << 4) | (self.minor & 0x0F)
    }

    /// Decodes the one-byte wire form.
    #[must_use]
    pub const fn from_wire(byte: u8) -> Self {
        Self {
            major: byte >> 4,
            minor: byte & 0x0F,
        }
    }

    /// Returns `true` if a cell of version `self` is acceptable to a receiver
    /// implementing `local`.
    #[must_use]
    pub const fn accepts(self, local: Self) -> bool {
        self.major == local.major && self.minor <= local.minor
    }

    /// Negotiates a common version between two peers.
    ///
    /// # Errors
    /// Returns [`Error::VersionUnsupported`] if the major versions differ.
    pub fn negotiate(self, peer: Self) -> Result<Self, Error> {
        if self.major != peer.major {
            return Err(Error::VersionUnsupported(peer.to_wire()));
        }
        Ok(Self {
            major: self.major,
            minor: self.minor.min(peer.minor),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::ProtocolVersion;

    #[test]
    fn wire_roundtrip() {
        let v = ProtocolVersion { major: 3, minor: 7 };
        assert_eq!(v.to_wire(), 0x37);
        assert_eq!(ProtocolVersion::from_wire(0x37), v);
    }

    #[test]
    fn acceptance_rules() {
        let local = ProtocolVersion { major: 0, minor: 1 };
        assert!(ProtocolVersion { major: 0, minor: 0 }.accepts(local));
        assert!(ProtocolVersion { major: 0, minor: 1 }.accepts(local));
        assert!(!ProtocolVersion { major: 0, minor: 2 }.accepts(local));
        assert!(!ProtocolVersion { major: 1, minor: 0 }.accepts(local));
    }

    #[test]
    fn negotiation_picks_lower_minor() {
        let a = ProtocolVersion { major: 0, minor: 3 };
        let b = ProtocolVersion { major: 0, minor: 1 };
        assert_eq!(a.negotiate(b).unwrap(), b);
        assert!(a.negotiate(ProtocolVersion { major: 1, minor: 0 }).is_err());
    }
}
