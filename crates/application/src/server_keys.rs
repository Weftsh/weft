//! Server keys (decision 0041): each server's agent gets a key naming its team and itself, signed by the
//! control plane, so an agent acts for its own server and team alone and checking it needs no lookup.

use weft_domain::{ServerId, ServerKey, TeamId};
use weft_ports::MessageAuth;

/// Signs and checks server keys under the control plane's key for them.
pub struct ServerKeys<'a, M: ?Sized> {
    pub auth: &'a M,
}

impl<M: ?Sized> std::fmt::Debug for ServerKeys<'_, M> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("ServerKeys { auth: <hidden> }")
    }
}

impl<M: MessageAuth + ?Sized> ServerKeys<'_, M> {
    /// The key for `server` of `team`: the same every time it is asked for.
    pub fn issue(&self, team: &TeamId, server: &ServerId) -> String {
        let key = ServerKey { team: team.clone(), server: server.clone() };
        key.write(&self.auth.sign(&key.message()))
    }

    /// Who a key says its holder is, if the control plane signed it; `None` for anything else.
    pub fn check(&self, key: &str) -> Option<ServerKey> {
        let (named, signature) = ServerKey::read(key)?;
        self.auth.verify(&named.message(), &signature).then_some(named)
    }
}

#[cfg(test)]
mod tests {
    use weft_adapter_fakes::TestMessageAuth;

    use super::*;

    fn ids(team: &str, server: &str) -> (TeamId, ServerId) {
        (TeamId::parse(team).unwrap(), ServerId::parse(server).unwrap())
    }

    #[test]
    fn a_key_it_issued_names_its_team_and_server() {
        let auth = TestMessageAuth::new("secret");
        let keys = ServerKeys { auth: &auth };
        let (team, server) = ids("team_a", "srv_1");
        let key = keys.issue(&team, &server);
        assert_eq!(key, keys.issue(&team, &server), "the same key every time");
        assert_eq!(keys.check(&key), Some(ServerKey { team, server }));
    }

    #[test]
    fn refuses_a_key_with_another_server_or_team_written_in() {
        let auth = TestMessageAuth::new("secret");
        let keys = ServerKeys { auth: &auth };
        let (team, server) = ids("team_a", "srv_1");
        let key = keys.issue(&team, &server);
        assert_eq!(keys.check(&key.replace("srv_1", "srv_2")), None);
        assert_eq!(keys.check(&key.replace("team_a", "team_b")), None);
    }

    #[test]
    fn refuses_a_key_signed_under_another_secret() {
        let (ours, theirs) = (TestMessageAuth::new("secret"), TestMessageAuth::new("another"));
        let (team, server) = ids("team_a", "srv_1");
        let forged = ServerKeys { auth: &theirs }.issue(&team, &server);
        assert_eq!(ServerKeys { auth: &ours }.check(&forged), None);
    }
}
