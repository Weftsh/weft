//! Server keys (decision 0041): each server's agent gets a key naming its team and itself, signed by the
//! control plane, so an agent acts for its own server and team alone and checking it needs no lookup.

use weft_domain::{ServerId, ServerKey, TeamId};
use weft_ports::{KeyId, MessageAuth};

use crate::key_ring::{KeyPhase, KeyRing};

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

impl<M: MessageAuth + ?Sized> ServerKeys<'_, KeyRing<M>> {
    /// Who a key says its holder is, and which of the control plane's keys signed it (decision 0176).
    pub fn check_keyed(&self, key: &str) -> Option<(ServerKey, KeyId)> {
        let (named, signature) = ServerKey::read(key)?;
        let under = self.auth.signed_under(&named.message(), &signature)?;
        Some((named, under.clone()))
    }

    /// The server's key under the key now used, for one signed under the key before: what a switched control plane
    /// hands an agent that calls with its old key. `None` for a key that needs no other, or that it did not sign.
    pub fn rekey(&self, key: &str) -> Option<String> {
        let (named, under) = self.check_keyed(key)?;
        let stale = self.auth.phase() == KeyPhase::Switched && under != *self.auth.using();
        stale.then(|| self.issue(&named.team, &named.server))
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use weft_adapter_fakes::TestMessageAuth;

    use super::*;
    use crate::key_ring::Keyed;

    fn keyed(key: &str) -> Keyed<dyn MessageAuth> {
        Keyed::new(KeyId::parse(key).unwrap(), Arc::new(TestMessageAuth::new(key)))
    }

    #[test]
    fn a_switched_control_plane_hands_a_server_its_key_under_the_new_key() {
        let (team, server) = ids("team_a", "srv_1");
        let old = ServerKeys { auth: &TestMessageAuth::new("old") }.issue(&team, &server);
        let switched = KeyRing::switched(keyed("new"), keyed("old"));
        let keys = ServerKeys { auth: &switched };
        let named = ServerKey { team, server: server.clone() };
        assert_eq!(keys.check_keyed(&old), Some((named.clone(), KeyId::parse("old").unwrap())));
        let new = keys.rekey(&old).unwrap();
        assert_eq!(keys.check_keyed(&new), Some((named, KeyId::parse("new").unwrap())));
        assert_eq!(
            ServerKeys { auth: &TestMessageAuth::new("new") }.check(&new).map(|key| key.server),
            Some(server)
        );
        assert_eq!(keys.rekey(&new), None, "already under the new key");
    }

    #[test]
    fn hands_no_new_key_before_the_switch_or_for_a_key_it_did_not_sign() {
        let (team, server) = ids("team_a", "srv_1");
        let old = ServerKeys { auth: &TestMessageAuth::new("old") }.issue(&team, &server);
        let accepting = KeyRing::accepting(keyed("old"), keyed("new"));
        assert_eq!(ServerKeys { auth: &accepting }.rekey(&old), None);
        let forged = ServerKeys { auth: &TestMessageAuth::new("stranger") }.issue(&team, &server);
        let switched = KeyRing::switched(keyed("new"), keyed("old"));
        assert_eq!(ServerKeys { auth: &switched }.check_keyed(&forged), None);
        assert_eq!(ServerKeys { auth: &switched }.rekey(&forged), None);
        assert_eq!(ServerKeys { auth: &switched }.rekey(&old.replace("srv_1", "srv_2")), None);
    }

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
