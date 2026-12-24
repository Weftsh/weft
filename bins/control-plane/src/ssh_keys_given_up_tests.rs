use std::sync::Arc;

use tokio::sync::Notify;
use weft_adapter_fakes::{FakeServers, TestSshKeys};
use weft_domain::{AgentReport, ConnectionKey, ServerConnection, SshTarget, TeamId, Timestamp};
use weft_ports::{InstallKeyStore, KEY_EDIT_COMMAND, Ran, Remote, RemoteError, RemoteShell, SshKeys};

use super::*;
use crate::http::tests::state;
use crate::state::InMemory;

type State = AppState<InMemory>;

/// `team`'s server `id` at `host`, which lets in Weft's key, installed, and its agent has called with its own key.
async fn installed(state: &State, servers: &FakeServers, id: &str, host: &str, team: &TeamId) {
    let id = ServerId::parse(id).unwrap();
    let pair = TestSshKeys::default().generate(&format!("weft@{id}"));
    servers.add(host, |_, _| (0, Vec::new(), Vec::new()));
    servers.authorize(host, "root", &pair.public);
    let sealed_key = state.sealer.seal(&pair.private, &weft_application::ssh_key_context(&id));
    let connection = ServerConnection {
        id: id.clone(),
        team: team.clone(),
        target: SshTarget::parse(host, None, None).unwrap(),
        key: Some(ConnectionKey { public_key: pair.public, sealed_key }),
        host_key: None,
        keep_key: false,
        key_mark: 0,
        created_at: Timestamp::from_millis(5),
    };
    state.servers.connect(connection, None).await.unwrap().unwrap();
    let (key, now) = (format!("ed25519:{id}"), Timestamp::from_millis(9));
    state.servers.admit(&id, team, 7, &key).await.unwrap();
    state.servers.own_key_used(&id, team, Some(&key)).await.unwrap();
    state.servers.seen(&id, team, &AgentReport::new("0.1.0", None), now).await.unwrap();
}

async fn held(state: &State, id: &str, team: &TeamId) -> bool {
    let server = ServerId::parse(id).unwrap();
    state.servers.connection(team, &server).await.unwrap().unwrap().key.is_some()
}

/// Servers of which those at 203.0.113.x do not answer until one elsewhere has.
#[derive(Clone)]
struct Silent {
    servers: FakeServers,
    answered: Arc<Notify>,
}

impl RemoteShell for Silent {
    async fn run(
        &self,
        remote: &Remote<'_>,
        command: &str,
        stdin: &[u8],
        limit: Duration,
    ) -> Result<Ran, RemoteError> {
        assert_eq!(command, KEY_EDIT_COMMAND, "a turn takes its line off and does nothing else");
        if remote.target.host.starts_with("203.0.113.") {
            self.answered.notified().await;
            self.answered.notify_one();
            return Err(RemoteError::Unreachable("it never answered".to_owned()));
        }
        let ran = self.servers.run(remote, command, stdin, limit).await;
        self.answered.notify_one();
        ran
    }
}

/// More silent servers of one team than it has turns, found first: another team's server has its line taken off before
/// any of them has answered, in the same turn.
#[tokio::test]
async fn servers_that_do_not_answer_hold_up_no_other_teams() {
    let servers = FakeServers::default();
    let state = state().with_shell(Silent { servers: servers.clone(), answered: Arc::default() });
    let (acme, globex) = (TeamId::parse("acme").unwrap(), TeamId::parse("globex").unwrap());
    for n in 0..=EACH_TEAM {
        installed(&state, &servers, &format!("srv_a{n}"), &format!("203.0.113.{n}"), &acme).await;
    }
    installed(&state, &servers, "srv_b", "198.51.100.1", &globex).await;
    let gave_up = tokio::time::timeout(Duration::from_secs(10), turn(&state)).await;
    assert_eq!(gave_up.expect("the turn waits on a silent server"), EACH_TEAM + 2);
    assert!(servers.authorized("198.51.100.1", "root").is_empty());
    for n in 0..=EACH_TEAM {
        assert!(!held(&state, &format!("srv_a{n}"), &acme).await);
    }
    assert_eq!(turn(&state).await, 0, "nothing is tried again");
}

/// What a turn has no time to begin on keeps its key, for the next.
#[tokio::test]
async fn a_server_whose_turn_comes_late_is_left_with_its_key() {
    let servers = FakeServers::default();
    let state = state().with_shell(servers.clone());
    let acme = TeamId::parse("acme").unwrap();
    installed(&state, &servers, "srv_1", "198.51.100.1", &acme).await;
    let long_ago = Instant::now().checked_sub(STARTS_WITHIN).unwrap();
    assert!(!give_up(state.clone(), ServerId::parse("srv_1").unwrap(), long_ago).await);
    assert!(held(&state, "srv_1", &acme).await && servers.ran().is_empty());
    assert_eq!(turn(&state).await, 1);
}

#[tokio::test(start_paused = true)]
async fn keys_that_are_due_are_looked_for_every_half_minute() {
    let servers = FakeServers::default();
    let state = state().with_shell(servers.clone());
    let acme = TeamId::parse("acme").unwrap();
    let mut loops = crate::loops::Loops::default();
    loops.start("SSH keys given up", run(state.clone()));
    tokio::time::sleep(Duration::from_secs(1)).await;
    for (id, host) in [("srv_1", "198.51.100.1"), ("srv_2", "198.51.100.2")] {
        installed(&state, &servers, id, host, &acme).await;
        assert!(held(&state, id, &acme).await);
        tokio::time::sleep(LOOK_EVERY).await;
        assert!(!held(&state, id, &acme).await && servers.authorized(host, "root").is_empty(), "{id}");
    }
}
