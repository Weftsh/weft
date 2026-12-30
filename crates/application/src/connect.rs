//! Connecting a server (decision 0016): a key of its own, sealed, and the script that installs Weft on it.

use weft_domain::{
    ConnectionKey, NeedsPlan, ServerCap, ServerConnection, ServerId, SshTarget, TargetError, TeamId,
};
use weft_ports::{Clock, Ids, Sealer, ServerStore, ServerStoreError, SshKeys};

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ConnectError {
    #[error("{0}")]
    InvalidTarget(#[from] TargetError),
    #[error(transparent)]
    NeedsPlan(#[from] NeedsPlan),
    /// Also what a server Weft made in a cloud account is answered with: it has no connection, and is to get none.
    #[error(
        "no server {0} is connected over SSH. One that Weft made in a cloud account is not reached over SSH and is not \
         to be connected; any other is connected with `weft servers connect <host>`"
    )]
    NotFound(String),
    #[error("servers are unavailable right now: {0}")]
    Unavailable(String),
}

impl From<ServerStoreError> for ConnectError {
    fn from(error: ServerStoreError) -> Self {
        match error {
            ServerStoreError::Unavailable(detail) => Self::Unavailable(detail),
        }
    }
}

/// What a sealed SSH key is bound to: it opens for this server alone.
pub fn ssh_key_context(server: &ServerId) -> String {
    format!("ssh-key/{server}")
}

#[derive(Debug)]
pub struct Connect<'a, S, K: ?Sized, X: ?Sized, I: ?Sized, C: ?Sized> {
    pub store: &'a S,
    pub keys: &'a K,
    pub sealer: &'a X,
    pub ids: &'a I,
    pub clock: &'a C,
}

impl<S: ServerStore, K: SshKeys + ?Sized, X: Sealer + ?Sized, I: Ids + ?Sized, C: Clock + ?Sized>
    Connect<'_, S, K, X, I, C>
{
    /// Records a server at `host` and makes it a key of its own; the private half is sealed before it is kept. A team
    /// held to `cap` servers (`Billing::may_add_server`) is refused one past it, however many it adds at once.
    /// `keep_key` is whether the team wants the key kept (decision 0251).
    pub async fn connect(
        &self,
        team: &TeamId,
        cap: Option<ServerCap>,
        host: &str,
        user: Option<&str>,
        port: Option<&str>,
        keep_key: bool,
    ) -> Result<ServerConnection, ConnectError> {
        let target = SshTarget::parse(host, user, port)?;
        let id =
            ServerId::parse(&self.ids.next("srv")).map_err(|e| ConnectError::Unavailable(e.to_string()))?;
        let pair = self.keys.generate(&format!("weft@{id}"));
        let sealed_key = self.sealer.seal(&pair.private, &ssh_key_context(&id));
        let connection = ServerConnection {
            id,
            team: team.clone(),
            target,
            key: Some(ConnectionKey { public_key: pair.public, sealed_key }),
            host_key: None,
            keep_key,
            key_mark: 0,
            created_at: self.clock.now(),
        };
        self.store.connect(connection.clone(), cap).await??;
        Ok(connection)
    }

    /// One of `team`'s connections; another team's is not found.
    pub async fn connection(&self, team: &TeamId, id: &str) -> Result<ServerConnection, ConnectError> {
        let server = ServerId::parse(id).map_err(|_| ConnectError::NotFound(id.to_owned()))?;
        self.store.connection(team, &server).await?.ok_or_else(|| ConnectError::NotFound(id.to_owned()))
    }
}

#[cfg(test)]
mod tests {
    use weft_adapter_fakes::{ManualClock, MemoryServers, SequentialIds, TestSealer, TestSshKeys};
    use weft_testkit::block_on;

    use super::*;

    #[test]
    fn keeps_the_private_half_sealed_for_that_server_alone() {
        let (store, keys, sealer, ids, clock) = (
            MemoryServers::default(),
            TestSshKeys::default(),
            TestSealer::default(),
            SequentialIds::default(),
            ManualClock::at(5),
        );
        let connect = Connect { store: &store, keys: &keys, sealer: &sealer, ids: &ids, clock: &clock };
        let team = TeamId::first();
        let first =
            block_on(connect.connect(&team, None, "203.0.113.10", Some("deploy"), None, true)).unwrap();
        let second =
            block_on(connect.connect(&team, None, "203.0.113.11", None, Some("2222"), false)).unwrap();
        let (key, other) = (first.key.clone().unwrap(), second.key.clone().unwrap());
        assert_ne!(key.public_key, other.public_key);
        assert_eq!((first.keep_key, second.keep_key), (true, false), "as the team said of each");
        assert!(key.public_key.ends_with(&format!("weft@{}", first.id)));
        let private = sealer.open(&key.sealed_key, &ssh_key_context(&first.id)).unwrap();
        assert!(private.starts_with("test-private-key-"));
        assert!(sealer.open(&key.sealed_key, &ssh_key_context(&second.id)).is_err());
        assert_eq!(block_on(connect.connection(&team, first.id.as_str())), Ok(first.clone()));
        assert!(matches!(block_on(connect.connection(&team, "srv_nope")), Err(ConnectError::NotFound(_))));
        let theirs = block_on(connect.connection(&TeamId::parse("team_other").unwrap(), first.id.as_str()));
        assert!(matches!(theirs, Err(ConnectError::NotFound(_))), "another team's connection is not found");
    }

    /// Nothing here says whether Weft made the server, so the words hold for one it did and for one there is not.
    #[test]
    fn a_server_that_is_not_connected_is_not_said_to_need_connecting_where_weft_made_it() {
        assert_eq!(
            ConnectError::NotFound("srv_x".to_owned()).to_string(),
            "no server srv_x is connected over SSH. One that Weft made in a cloud account is not reached over SSH and \
             is not to be connected; any other is connected with `weft servers connect <host>`"
        );
    }

    /// Each was told of room before any was kept: the store that keeps them has the last word.
    #[test]
    fn connects_no_server_past_what_the_team_may_hold_without_a_plan() {
        let (store, keys, sealer, ids, clock) = (
            MemoryServers::default(),
            TestSshKeys::default(),
            TestSealer::default(),
            SequentialIds::default(),
            ManualClock::at(5),
        );
        let connect = Connect { store: &store, keys: &keys, sealer: &sealer, ids: &ids, clock: &clock };
        let cap = Some(ServerCap { most: 2, why: NeedsPlan::ThirdServer });
        let add = |host| block_on(connect.connect(&TeamId::first(), cap, host, None, None, true));
        assert!(add("203.0.113.10").is_ok() && add("203.0.113.11").is_ok());
        assert_eq!(add("203.0.113.12"), Err(ConnectError::NeedsPlan(NeedsPlan::ThirdServer)));
        assert_eq!(block_on(store.connections(&TeamId::first())).unwrap().len(), 2);
    }

    #[test]
    fn refuses_a_host_that_is_not_one() {
        let (store, keys, sealer, ids, clock) = (
            MemoryServers::default(),
            TestSshKeys::default(),
            TestSealer::default(),
            SequentialIds::default(),
            ManualClock::at(5),
        );
        let connect = Connect { store: &store, keys: &keys, sealer: &sealer, ids: &ids, clock: &clock };
        let refused =
            block_on(connect.connect(&TeamId::first(), None, "a.example; reboot", None, None, true));
        assert!(matches!(refused, Err(ConnectError::InvalidTarget(_))));
    }
}
