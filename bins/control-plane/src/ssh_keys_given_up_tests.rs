use std::sync::Arc;

use tokio::sync::Notify;
use weft_adapter_fakes::{FakeServers, TestSshKeys};
use weft_domain::{AgentReport, ConnectionKey, ServerConnection, SshTarget, TeamId, Timestamp};
use weft_ports::{
    ActivityStore, InstallKeyStore, KEY_EDIT_COMMAND, Ran, Remote, RemoteError, RemoteShell, SshKeys,
};
use weft_testkit::time_that_ran::Limit;

use super::*;
use crate::http::tests::state;
use crate::loop_places::Places;
use crate::state::InMemory;

#[path = "ssh_keys_given_up_teams_tests.rs"]
mod teams;

type State = AppState<InMemory>;

/// What a turn is given while nobody stops the control plane.
fn running() -> Stopping {
    tokio::sync::watch::channel(false).1
}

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
    state.servers.admit(&id, team, 7, &key, None).await.unwrap();
    state.servers.own_key_used(&id, team, Some(&key), None).await.unwrap();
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
    let gave_up = Limit::of(Duration::from_secs(10)).wait_for(turn(&state, &running())).await;
    assert_eq!(gave_up.expect("the turn waits on a silent server"), EACH_TEAM + 2);
    assert!(servers.authorized("198.51.100.1", "root").is_empty());
    for n in 0..=EACH_TEAM {
        assert!(!held(&state, &format!("srv_a{n}"), &acme).await);
    }
    assert_eq!(turn(&state, &running()).await, 0, "nothing is tried again");
}

/// What a turn has no time to begin on keeps its key, for the next.
#[tokio::test]
async fn a_server_whose_turn_comes_late_is_left_with_its_key() {
    let servers = FakeServers::default();
    let state = state().with_shell(servers.clone());
    let acme = TeamId::parse("acme").unwrap();
    installed(&state, &servers, "srv_1", "198.51.100.1", &acme).await;
    let late = Begins::since(STARTS_WITHIN, STARTS_WITHIN);
    assert!(!give_up(state.clone(), ServerId::parse("srv_1").unwrap(), late, running()).await);
    assert!(held(&state, "srv_1", &acme).await && servers.ran().is_empty());
    assert_eq!(turn(&state, &running()).await, 1);
}

#[tokio::test(start_paused = true)]
async fn keys_that_are_due_are_looked_for_every_half_minute() {
    let servers = FakeServers::default();
    let state = state().with_shell(servers.clone());
    let acme = TeamId::parse("acme").unwrap();
    let mut loops = crate::loops::Loops::default();
    loops.start_finishing("SSH keys given up", |stopping| run(state.clone(), stopping));
    tokio::time::sleep(Duration::from_secs(1)).await;
    for (id, host) in [("srv_1", "198.51.100.1"), ("srv_2", "198.51.100.2")] {
        installed(&state, &servers, id, host, &acme).await;
        assert!(held(&state, id, &acme).await);
        tokio::time::sleep(LOOK_EVERY).await;
        assert!(!held(&state, id, &acme).await && servers.authorized(host, "root").is_empty(), "{id}");
    }
}

/// A server that answers `after` it was signed in to.
struct Slow {
    servers: FakeServers,
    after: Duration,
    signed_in: Arc<Notify>,
}

impl RemoteShell for Slow {
    async fn run(
        &self,
        remote: &Remote<'_>,
        command: &str,
        stdin: &[u8],
        limit: Duration,
    ) -> Result<Ran, RemoteError> {
        self.signed_in.notify_one();
        tokio::time::sleep(self.after).await;
        self.servers.run(remote, command, stdin, limit).await
    }
}

/// The control plane is stopped while a turn waits on a server that answers `after` it was signed in to: how long it
/// took to stop, why the team is told the key was given up, once, and whether Weft's line is still there.
async fn stopped_while_a_server_answers(after: Duration) -> (Duration, String, bool) {
    let (servers, signed_in) = (FakeServers::default(), Arc::new(Notify::new()));
    let state =
        state().with_shell(Slow { servers: servers.clone(), after, signed_in: Arc::clone(&signed_in) });
    let acme = TeamId::parse("acme").unwrap();
    installed(&state, &servers, "srv_1", "198.51.100.1", &acme).await;
    let mut loops = crate::loops::Loops::default();
    loops.start_finishing("SSH keys given up", |stopping| run(state.clone(), stopping));
    signed_in.notified().await;
    assert!(
        !held(&state, "srv_1", &acme).await,
        "forgotten before Weft signs in, so no later turn tells of it"
    );
    let asked = tokio::time::Instant::now();
    loops.finish().await;
    let told = state.activity.recent(&acme, 10).await.unwrap();
    let mut told = told.into_iter().filter(|entry| entry.what == "gave up its SSH key to srv_1");
    let why = told.next().expect("the team is told before the control plane leaves").why;
    assert_eq!(told.next(), None, "told once");
    (asked.elapsed(), why, !servers.authorized("198.51.100.1", "root").is_empty())
}

#[tokio::test(start_paused = true)]
async fn a_control_plane_stopped_in_a_turn_tells_the_team_which_line_a_silent_server_may_still_have() {
    let (took, why, line_there) = stopped_while_a_server_answers(Duration::from_secs(3600)).await;
    assert!(took < Duration::from_secs(5), "the control plane's next start waited {took:?}");
    assert!(line_there);
    assert!(why.contains("Weft was stopped before the server had answered"), "{why}");
    assert!(
        why.contains("remove this line from ~/.ssh/authorized_keys there, if it is there: ssh-"),
        "{why}"
    );
}

#[tokio::test(start_paused = true)]
async fn a_control_plane_stopped_in_a_turn_lets_a_server_that_answers_finish() {
    let (_, why, line_there) = stopped_while_a_server_answers(Duration::from_secs(1)).await;
    assert!(!line_there && !why.contains("could not"), "{why}");
}

/// A control plane that is stopping begins on no server: its key is held still, for the one that starts next.
#[tokio::test]
async fn a_turn_begins_on_no_server_once_the_control_plane_is_stopping() {
    let servers = FakeServers::default();
    let state = state().with_shell(servers.clone());
    let acme = TeamId::parse("acme").unwrap();
    installed(&state, &servers, "srv_1", "198.51.100.1", &acme).await;
    let (_asks, stopping) = tokio::sync::watch::channel(true);
    assert_eq!(turn(&state, &stopping).await, 0);
    assert!(held(&state, "srv_1", &acme).await && servers.ran().is_empty());
}

/// A server that answers at once, and at each sign-in how many keys were forgotten by then and how many teams told.
#[derive(Clone)]
struct Counting {
    servers: FakeServers,
    /// The control plane's stores, by a state with another shell.
    state: State,
    seen: Arc<std::sync::Mutex<Vec<(usize, usize)>>>,
}

fn of_eight(n: usize) -> TeamId {
    TeamId::parse(&format!("team_{}", n % 8)).unwrap()
}

impl RemoteShell for Counting {
    async fn run(
        &self,
        remote: &Remote<'_>,
        command: &str,
        stdin: &[u8],
        limit: Duration,
    ) -> Result<Ran, RemoteError> {
        let (mut forgotten, mut told) = (0, 0);
        for n in 0..32 {
            forgotten += usize::from(!held(&self.state, &format!("srv_{n}"), &of_eight(n)).await);
        }
        for t in 0..8 {
            let entries = self.state.activity.recent(&of_eight(t), 100).await.unwrap();
            told += entries.iter().filter(|entry| entry.what.starts_with("gave up its SSH key")).count();
        }
        self.seen.lock().unwrap().push((forgotten, told));
        self.servers.run(remote, command, stdin, limit).await
    }
}

/// What a crash between the two leaves no word of (decision 0251) does not grow with how many keys are due.
#[tokio::test]
async fn a_key_that_was_forgotten_goes_before_those_that_were_not() {
    let (servers, mut state) = (FakeServers::default(), state());
    state.database.loop_places = Places::among(5);
    assert_eq!(state.database.loop_places.most(), 1);
    for n in 0..32 {
        installed(&state, &servers, &format!("srv_{n}"), &format!("198.51.100.{n}"), &of_eight(n)).await;
    }
    let shell = Counting { servers: servers.clone(), state: state.clone(), seen: Arc::default() };
    let state = state.with_shell(shell.clone());
    assert_eq!(turn(&state, &running()).await, 32);
    let seen = shell.seen.lock().unwrap().clone();
    assert!(seen[0].0 <= 2, "signed in to the first server after {} keys were forgotten", seen[0].0);
    // A few are begun while the first servers are asked. All 32, where those not begun wait beside those that are.
    assert!(seen.iter().all(|(forgotten, told)| forgotten - told <= 8), "forgotten and told: {seen:?}");
}

/// Every place the loops share, had by others.
async fn every_place(places: &Places) -> Vec<Option<tokio::sync::SemaphorePermit<'_>>> {
    let mut had = Vec::new();
    for _ in 0..places.most() {
        had.push(places.place().await);
    }
    had
}

/// A control plane where `srv_1`'s key is due, the places its loops share, and its servers.
async fn one_due() -> (State, Places, TeamId, FakeServers) {
    let servers = FakeServers::default();
    let state = state().with_shell(servers.clone());
    let acme = TeamId::parse("acme").unwrap();
    installed(&state, &servers, "srv_1", "198.51.100.1", &acme).await;
    let places = state.database.loop_places.clone();
    (state, places, acme, servers)
}

/// `srv_1`'s key given up in a turn that began `ago`, up to where it waits for a place.
async fn waiting(state: &State, ago: Duration, stopping: Stopping) -> tokio::task::JoinHandle<bool> {
    let begins = Begins::since(ago, STARTS_WITHIN);
    let giving = tokio::spawn(give_up(state.clone(), ServerId::parse("srv_1").unwrap(), begins, stopping));
    tokio::task::yield_now().await;
    assert!(!giving.is_finished(), "it waited for no place");
    giving
}

/// It had time as it began to wait, and none once it had a place.
#[tokio::test]
async fn a_server_that_waited_too_long_for_a_place_keeps_its_key() {
    let (state, places, acme, servers) = one_due().await;
    let had = every_place(&places).await;
    let short = Duration::from_millis(300);
    let giving = waiting(&state, STARTS_WITHIN - short, running()).await;
    tokio::time::sleep(short).await;
    drop(had);
    assert!(!giving.await.unwrap());
    assert!(held(&state, "srv_1", &acme).await && servers.ran().is_empty());
    assert_eq!(turn(&state, &running()).await, 1, "the next turn's");
}

/// Nobody gives a place back, and the control plane leaves all the same.
#[tokio::test]
async fn a_server_that_waits_for_a_place_as_the_control_plane_is_stopped_keeps_its_key() {
    let (state, places, acme, servers) = one_due().await;
    let _had = every_place(&places).await;
    let (asks, stopping) = tokio::sync::watch::channel(false);
    let giving = waiting(&state, Duration::ZERO, stopping).await;
    asks.send_replace(true);
    let gave_up = Limit::of(Duration::from_secs(5)).wait_for(giving).await;
    assert!(!gave_up.expect("it waits for a place still").unwrap());
    assert!(held(&state, "srv_1", &acme).await && servers.ran().is_empty());
}

/// The key is forgotten by then: no later turn would say which line is left.
#[tokio::test(start_paused = true)]
async fn a_control_plane_that_is_stopped_writes_down_what_it_began_whoever_has_the_places() {
    let (state, places, acme, servers) = one_due().await;
    let signed_in = Arc::new(Notify::new());
    let silent = Slow { servers, after: Duration::from_secs(3600), signed_in: Arc::clone(&signed_in) };
    let state = state.with_shell(silent);
    let mut loops = crate::loops::Loops::default();
    loops.start_finishing("SSH keys given up", |stopping| run(state.clone(), stopping));
    signed_in.notified().await;
    let _had = every_place(&places).await;
    let asked = tokio::time::Instant::now();
    let finished = tokio::time::timeout(Duration::from_secs(60), loops.finish()).await;
    assert!(finished.is_ok() && asked.elapsed() < Duration::from_secs(5), "{:?}", asked.elapsed());
    let told = state.activity.recent(&acme, 10).await.unwrap();
    assert_eq!(told[0].what, "gave up its SSH key to srv_1", "{told:?}");
    assert!(told[0].why.contains("remove this line from ~/.ssh/authorized_keys there"), "{told:?}");
}

/// The session's first entry is refused, so nothing is run on the server; the place is given back.
#[tokio::test]
async fn a_server_whose_team_has_no_audit_trail_is_not_signed_in_to() {
    let (state, places, acme, servers) = one_due().await;
    state.activity.refuse_for(&acme);
    assert_eq!(turn(&state, &running()).await, 1);
    assert!(servers.ran().is_empty() && !servers.authorized("198.51.100.1", "root").is_empty());
    assert_eq!(places.free(), places.most());
}
