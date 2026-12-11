//! A server's install key (decision 0180): what an install carries in place of the server's own key. It names the team
//! and the server and when the install was made, and is answered with the server's own key; once the server's own key
//! has been used, it and every install key made before it open nothing. Signing and checking are a port's job, keeping
//! the stamps a store's; what is signed, how a key is written and when one is accepted are decided here, as
//! `specs/tla/InstallKey.tla` models them.

use crate::ServerKey;
use crate::ids::{ServerId, TeamId};
use crate::server_key::{hex, unhex};

/// Who an install key says its holder is, and when its install was made.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstallKey {
    pub team: TeamId,
    pub server: ServerId,
    /// The control plane's clock, in milliseconds, when the install was made: a later install of the server is newer.
    pub stamp: u64,
}

/// The first part of every install key, apart from a server's own key's `wsa1`.
const KIND: &str = "wse1";

impl InstallKey {
    /// What the control plane signs: what it is for, then the team, the server and the stamp, so neither a server's own
    /// key nor any other signature reads as an install key's.
    pub fn message(&self) -> Vec<u8> {
        format!("weft server install key v1\n{}\n{}\n{}", self.team, self.server, self.stamp).into_bytes()
    }

    /// The key as an install carries it: `wse1.<team>.<server>.<stamp>.<signature in hex>`.
    pub fn write(&self, signature: &[u8]) -> String {
        format!("{KIND}.{}.{}.{}.{}", self.team, self.server, self.stamp, hex(signature))
    }

    /// The names and stamp a key carries and its signature, or `None` for anything not written as an install key.
    pub fn read(key: &str) -> Option<(Self, Vec<u8>)> {
        let mut parts = key.split('.');
        let (kind, team, server, stamp, hex) =
            (parts.next()?, parts.next()?, parts.next()?, parts.next()?, parts.next()?);
        if kind != KIND || parts.next().is_some() || !stamp.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        let stamp = stamp.parse().ok().filter(|stamp| *stamp > 0)?;
        let signature = unhex(hex)?;
        let key = Self { team: TeamId::parse(team).ok()?, server: ServerId::parse(server).ok()?, stamp };
        Some((key, signature))
    }

    /// The server's own key this install key is answered with.
    pub fn holder(&self) -> ServerKey {
        ServerKey { team: self.team.clone(), server: self.server.clone() }
    }
}

/// What the store keeps for a server's install keys: `used`, the stamp of the newest it has accepted, and `sealed`, the
/// newest of those the server's own key has been used since. Both start at 0, no install key accepted.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct InstallStamps {
    pub used: u64,
    pub sealed: u64,
}

impl InstallStamps {
    /// Whether an install key stamped `stamp` is accepted: while it is newer than any the own key has been used since.
    pub fn accepts(self, stamp: u64) -> bool {
        self.sealed < stamp
    }

    /// The stamps once an install key stamped `stamp` is accepted, or `None` when it is refused.
    pub fn accept(self, stamp: u64) -> Option<Self> {
        self.accepts(stamp).then_some(Self { used: self.used.max(stamp), ..self })
    }

    /// The stamps once the server's own key is used: sealed up to the newest install key accepted, never further, so
    /// an install made since and not yet used keeps working.
    pub fn own_key_used(self) -> Self {
        Self { sealed: self.sealed.max(self.used), ..self }
    }
}

#[cfg(test)]
#[path = "install_key_tests.rs"]
mod tests;
