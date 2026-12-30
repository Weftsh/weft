//! How much of the database a turn that gives up Weft's own SSH keys takes (decision 1288): of ten connections the two
//! the loops share, however many keys are due, and none while a server is asked.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use tokio::sync::watch;
use weft_adapter_fakes::{FakeServers, ManualClock, TestSshKeys};
use weft_adapter_postgres::Shares;
use weft_domain::{AgentReport, ConnectionKey, ServerConnection, ServerId, SshTarget, TeamId, Timestamp};
use weft_ports::{
    ActivityStore as _, InstallKeyStore as _, Ran, Remote, RemoteError, RemoteShell, ServerStore as _,
    SshInstallStore as _, SshKeys as _,
};
use weft_testkit::time_that_ran::Limit;

use super::relay::{Relay, new_database};
use super::sweep_places::stale_uploads;
use super::teams::plane_sharing;
use crate::ssh_keys_given_up::turn;
use crate::state::{AppState, Postgres};
use crate::upload_sweep::sweep;

/// A few milliseconds: enough for all that may be asked beside something else to be.
const AWAY: Duration = Duration::from_millis(5);

/// As many servers of each team as a turn signs in to at once, and as many teams as make up all it does.
const TEAMS: usize = 8;
const EACH: usize = 4;
const DUE: usize = TEAMS * EACH;

fn team(t: usize) -> TeamId {
    TeamId::parse(&format!("team_k{t}")).unwrap()
}

/// `EACH` servers of each of `TEAMS` teams, installed, that let in Weft's key and whose agent has called with its own.
async fn keys_due(state: &AppState<Postgres>) -> FakeServers {
    let (servers, pairs) = (FakeServers::default(), TestSshKeys::default());
    for (t, n) in (0..DUE).map(|at| (at % TEAMS, at)) {
        let (team, host) = (team(t), format!("198.51.100.{n}"));
        let id = ServerId::parse(&format!("srv_k{n}")).unwrap();
        let pair = pairs.generate(&format!("weft@{id}"));
        servers.add(&host, |_, _| (0, Vec::new(), Vec::new()));
        servers.authorize(&host, "root", &pair.public);
        let sealed_key = state.sealer.seal(&pair.private, &weft_application::ssh_key_context(&id));
        let connection = ServerConnection {
            id: id.clone(),
            team: team.clone(),
            target: SshTarget::parse(&host, None, None).unwrap(),
            key: Some(ConnectionKey { public_key: pair.public, sealed_key }),
            host_key: None,
            keep_key: false,
            key_mark: 0,
            created_at: Timestamp::from_millis(5),
        };
        state.servers.connect(connection, None).await.unwrap().unwrap();
        let own = format!("ed25519:{id}");
        state.servers.admit(&id, &team, 7, &own, None).await.unwrap();
        state.servers.own_key_used(&id, &team, Some(&own), None).await.unwrap();
        let called = AgentReport::new("0.1.0", None);
        state.servers.seen(&id, &team, &called, Timestamp::from_millis(9)).await.unwrap();
    }
    assert_eq!(left(state).await, DUE);
    servers
}

/// How many keys are due still.
async fn left(state: &AppState<Postgres>) -> usize {
    state.servers.keys_due(Timestamp::from_millis(9)).await.unwrap().len()
}

/// A control plane with ten connections to the database at `url`, which is `AWAY`, two hours after all in it was made.
async fn far(url: &str, shell: impl RemoteShell + 'static) -> (Relay, AppState<Postgres>) {
    let relay = Relay::slow(url, AWAY).await;
    let mut state = plane_sharing(&relay.url, Shares::of(10).unwrap()).await.with_shell(shell);
    state.clock = Arc::new(ManualClock::at(2 * 60 * 60 * 1_000));
    (relay, state)
}

/// What a turn is given while nobody stops the control plane.
fn running() -> watch::Receiver<bool> {
    watch::channel(false).1
}

/// Every server's line is off, by one session each, and its team was told once: the session's two entries around it.
async fn each_given_up_once(state: &AppState<Postgres>, servers: &FakeServers) {
    assert_eq!((left(state).await, servers.ran().len()), (0, DUE));
    for n in 0..DUE {
        assert!(servers.authorized(&format!("198.51.100.{n}"), "root").is_empty(), "srv_k{n}");
        let mut told = state.activity.recent(&team(n % TEAMS), 100).await.unwrap();
        told.retain(|entry| entry.what.split([' ', ':']).any(|word| word == format!("srv_k{n}")));
        told.reverse();
        let begins = ["began an SSH session", "ended an SSH session", "gave up its SSH key"];
        assert_eq!(told.len(), begins.len(), "{told:?}");
        assert!(told.iter().zip(begins).all(|(entry, words)| entry.what.starts_with(words)), "{told:?}");
        assert!(told.iter().all(|entry| entry.done && !entry.why.contains("could not")), "{told:?}");
    }
}

/// Until 27 December 2026 it had all ten.
#[tokio::test]
async fn a_turn_holds_two_connections_at_most_however_many_keys_are_due() {
    let url = new_database("given_up_places").await;
    let servers = keys_due(&plane_sharing(&url, Shares::default()).await).await;
    let (relay, state) = far(&url, servers.clone()).await;
    assert_eq!(turn(&state, &running()).await, DUE);
    assert_eq!(relay.most_out(), 2);
    each_given_up_once(&state, &servers).await;
}

#[tokio::test]
async fn a_turn_and_the_uploads_sweep_at_once_hold_two_connections_at_most() {
    let url = new_database("given_up_and_sweep").await;
    let before = plane_sharing(&url, Shares::default()).await;
    let (servers, buckets) = (keys_due(&before).await, Arc::default());
    stale_uploads(&before, &buckets, 32).await;
    let (relay, state) = far(&url, servers.clone()).await;
    let state = state.with_buckets(buckets);
    let stays = running();
    assert_eq!(tokio::join!(turn(&state, &stays), sweep(&state)), (DUE, 64));
    assert_eq!(relay.most_out(), 2);
    each_given_up_once(&state, &servers).await;
}

/// Servers that take the connection and never answer, and how many were signed in to.
#[derive(Clone, Default)]
struct Silent(Arc<AtomicUsize>);

impl RemoteShell for Silent {
    async fn run(&self, _: &Remote<'_>, _: &str, _: &[u8], _: Duration) -> Result<Ran, RemoteError> {
        self.0.fetch_add(1, Ordering::Relaxed);
        std::future::pending().await
    }
}

#[tokio::test]
async fn no_connection_is_out_while_the_servers_are_asked_and_none_has_answered() {
    let url = new_database("given_up_silent").await;
    keys_due(&plane_sharing(&url, Shares::default()).await).await;
    let silent = Silent::default();
    let (relay, state) = far(&url, silent.clone()).await;
    let turning = tokio::spawn(async move { turn(&state, &running()).await });
    let every_server = async {
        while silent.0.load(Ordering::Relaxed) < DUE {
            tokio::time::sleep(AWAY).await;
        }
        relay.all_given_back(0).await;
    };
    Limit::of(Duration::from_secs(15))
        .wait_for(every_server)
        .await
        .expect("a server waits for a place, or a place for a server");
    assert!(!turning.is_finished());
    turning.abort();
}

/// `specs/tla/SshKeyGivenUp.tla`: whether a key is due is judged and the key forgotten in one step of the store
/// (`SshKeyGivenUpMC.must-fail-two-steps.cfg`), whenever a turn's places let it come to that step.
#[tokio::test]
async fn two_control_planes_at_once_give_each_key_up_once_and_tell_its_team_once() {
    let url = new_database("given_up_two_planes").await;
    let servers = keys_due(&plane_sharing(&url, Shares::default()).await).await;
    let ((one_relay, one), (other_relay, other)) =
        (far(&url, servers.clone()).await, far(&url, servers.clone()).await);
    let (stays, stays_too) = (running(), running());
    let (mine, theirs) = tokio::join!(turn(&one, &stays), turn(&other, &stays_too));
    assert_eq!(mine + theirs, DUE);
    assert!(mine > 0 && theirs > 0, "{mine} and {theirs}: never both at work, so this showed nothing");
    assert_eq!((one_relay.most_out(), other_relay.most_out()), (2, 2));
    each_given_up_once(&one, &servers).await;
}
