//! A server's own key (decision 0041): it names the team and the server its agent acts for, and carries the
//! control plane's signature over both. Making and checking the signature is a port's job; what is signed,
//! and how a key is written, is decided here.

use crate::ids::{ServerId, TeamId};

/// Who a server key says its holder is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServerKey {
    pub team: TeamId,
    pub server: ServerId,
}

/// The first part of every key, so a key is known by sight and a later kind can be told apart.
const KIND: &str = "wsa1";

impl ServerKey {
    /// What the control plane signs: what it is for, then the team and the server, so a signature made for
    /// anything else never reads as a key's.
    pub fn message(&self) -> Vec<u8> {
        format!("weft server key v1\n{}\n{}", self.team, self.server).into_bytes()
    }

    /// The key as the agent holds it: `wsa1.<team>.<server>.<signature in hex>`. Ids never hold a dot.
    pub fn write(&self, signature: &[u8]) -> String {
        format!("{KIND}.{}.{}.{}", self.team, self.server, hex(signature))
    }

    /// The names a key carries and its signature, or `None` for anything not written as a key. Whether the
    /// signature is the control plane's is for the caller to check.
    pub fn read(key: &str) -> Option<(Self, Vec<u8>)> {
        let mut parts = key.split('.');
        let (kind, team, server, hex) = (parts.next()?, parts.next()?, parts.next()?, parts.next()?);
        if kind != KIND || parts.next().is_some() {
            return None;
        }
        let signature = unhex(hex)?;
        let key = Self { team: TeamId::parse(team).ok()?, server: ServerId::parse(server).ok()? };
        Some((key, signature))
    }

    /// The team and server a server's own key or its install key (decision 0180) names, without checking its
    /// signature: what tells the agent whether a key handed to it is its own server's.
    pub fn holder(key: &str) -> Option<Self> {
        Self::read(key)
            .map(|(named, _)| named)
            .or_else(|| crate::InstallKey::read(key).map(|(k, _)| k.holder()))
    }
}

/// A signature as a key writes it: two lowercase hex digits a byte.
pub(crate) fn hex(signature: &[u8]) -> String {
    signature.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// A signature written as hex, or `None` for anything empty or not two hex digits a byte.
pub(crate) fn unhex(hex: &str) -> Option<Vec<u8>> {
    if hex.is_empty() || !hex.len().is_multiple_of(2) {
        return None;
    }
    hex.as_bytes()
        .chunks(2)
        .map(|pair| u8::from_str_radix(std::str::from_utf8(pair).ok()?, 16).ok())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(team: &str, server: &str) -> ServerKey {
        ServerKey { team: TeamId::parse(team).unwrap(), server: ServerId::parse(server).unwrap() }
    }

    #[test]
    fn reads_back_the_names_and_signature_it_was_written_with() {
        let written = key("team_a", "srv_1").write(&[0x00, 0xab, 0xff]);
        assert_eq!(written, "wsa1.team_a.srv_1.00abff");
        assert_eq!(ServerKey::read(&written), Some((key("team_a", "srv_1"), vec![0x00, 0xab, 0xff])));
    }

    #[test]
    fn signs_the_team_and_the_server_so_neither_can_be_swapped() {
        let one = key("team_a", "srv_1").message();
        assert_ne!(one, key("team_b", "srv_1").message());
        assert_ne!(one, key("team_a", "srv_2").message());
        // A team and server that run together differently still sign differently.
        assert_ne!(key("team_a", "b_srv").message(), key("team_a_b", "srv").message());
    }

    #[test]
    fn reads_nothing_that_is_not_written_as_a_key() {
        for text in [
            "",
            "features-agent-features-agent-0000",
            "wsa1.team_a.srv_1",
            "wsa1.team_a.srv_1.",
            "wsa1.team_a.srv_1.abc",
            "wsa1.team_a.srv_1.zz",
            "wsa1.team_a.srv_1.00.00",
            "wsa2.team_a.srv_1.00",
            "wsa1.Team A.srv_1.00",
            "wsa1.team_a..00",
        ] {
            assert_eq!(ServerKey::read(text), None, "{text}");
        }
    }
}
