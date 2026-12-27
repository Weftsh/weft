//! Where the edge address is, read again soon after a move and told to the team's servers (`crate::edge_again`,
//! decisions 0086 and 0210). Time is tokio's own, stopped, and goes on only as everyone waits: a look at every edge
//! begins at each whole `run_every` pause, and the reads after a move at each 2 seconds from it.

use std::sync::Arc;
use std::time::Duration;

use serde_json::{Value, json};
use tokio::sync::mpsc::{UnboundedSender, unbounded_channel};
use tokio::task::JoinHandle;
use tokio::time::Instant;
use weft_adapter_fakes::{CannedProbe, ManualClock, MemoryChangeFeed};
use weft_application::ServerKeys;
use weft_domain::{CloudKind, ServerId, TeamId};
use weft_ports::{Clock, CloudStore, ComputeProvider, EdgeStore, EdgeWritten, ProviderError};

use super::super::held_claim_tests::moment_of;
use super::super::router;
use super::super::routing_table::{table_for, tagged};
use super::super::servers::release;
use super::super::tests::{State, call};
use super::loop_tests::Plane;
use crate::changes::{Changes, HeldFor};

const KIND: CloudKind = CloudKind::Hetzner;
/// Long enough that no second look comes while an address is read again.
const MINUTE: Duration = Duration::from_secs(60);

/// Once `seconds` have passed since `start`, and all that was due by then is done.
async fn at(start: Instant, seconds: f64) {
    tokio::time::sleep_until(start + Duration::from_secs_f64(seconds)).await;
}

/// The server that the table of `server` says the address is at.
async fn said(state: &State, team: &TeamId, server: &ServerId) -> Option<String> {
    table_for(state, team, Some(server)).await.ok().unwrap().edge_at.expect("edge mode is on").server
}

/// A claim of `server`'s, held on `state` for 20 seconds with the table it has now, as it is made at the server's own
/// moment: its answer.
async fn claims(state: &State, team: &TeamId, server: &ServerId) -> JoinHandle<Value> {
    let moment = moment_of(server.as_str(), HeldFor::Work, state.clock.now());
    let mut state = state.clone();
    state.clock = Arc::new(ManualClock::at(moment.as_millis()));
    let table = table_for(&state, team, Some(server)).await.ok().unwrap();
    let hello = json!({
        "server": server.as_str(), "wait_seconds": 20, "routes": tagged(&state, &table).1,
        "memory_mb": 4096, "edge_ready": true,
    });
    let key = ServerKeys { auth: state.server_keys.as_ref() }.issue(team, server);
    let app = router(state.clone());
    let held = state.changes.held(team);
    let claim = tokio::spawn(async move {
        call(&app, "POST".parse().unwrap(), "/v1/agent/claim", Some(hello), Some(&key)).await.1
    });
    while state.changes.held(team) == held {
        tokio::task::yield_now().await;
    }
    claim
}

impl Plane {
    /// With the default 10 connections to the database: 4 locks, and 1 look in each cloud at once.
    fn with_few_connections() -> Self {
        let mut plane = Self::new();
        plane.state.database.edge_places = crate::edge::EdgePlaces::among(4);
        plane
    }

    fn looks_every(&self, pause: Duration) -> JoinHandle<()> {
        let (state, now) = (self.state.clone(), self.clock.now());
        tokio::spawn(crate::edge::run_every(pause, state, CannedProbe::default(), now))
    }

    /// The reads after a move alone, of the teams that are named to them.
    fn reads_again(&self) -> (UnboundedSender<TeamId>, JoinHandle<()>) {
        let ((moving, named), state) = (unbounded_channel(), self.state.clone());
        (moving, tokio::spawn(async move { crate::edge_again::read_again(&state, KIND, named).await }))
    }

    /// Two minutes in which none of `teams`' holders calls in: the next look gives the address to the other server.
    async fn holders_fail(&self, calling: &[(&TeamId, &ServerId)]) {
        self.clock.advance(Duration::from_secs(120));
        for (team, server) in calling {
            self.calls_in(team, server).await;
        }
    }

    async fn address(&self, team: &TeamId) -> String {
        self.state.servers.edge(team).await.unwrap().unwrap().address_id
    }

    /// How often `team`'s provider was asked where its address is, and to move it.
    async fn asked(&self, team: &TeamId, kind: CloudKind) -> (u32, u32) {
        self.cloud(kind).asked_of_address(&self.address(team).await)
    }

    /// The machine of `server`, by the provider's id.
    async fn machine(&self, team: &TeamId, server: &ServerId) -> String {
        let made = self.state.clouds.servers(team).await.unwrap();
        let its = made.into_iter().find(|made| &made.id == server).unwrap();
        its.machine.unwrap().as_str().to_owned()
    }
}

/// `EdgeCertificatesMC.must-fail-accepted`: the word is given once the address was read there, not at the yes.
#[tokio::test(start_paused = true)]
async fn every_server_is_told_within_two_seconds_that_the_address_arrived_and_no_other_team_is() {
    let mut plane = Plane::new();
    let feed = MemoryChangeFeed::default();
    plane.state.changes = Changes::shared(feed.clone()).await.unwrap();
    let mut elsewhere = plane.state.clone();
    elsewhere.changes = Changes::shared(feed).await.unwrap();
    let (team, [failed, next]) = plane.team("team_a", KIND).await;
    let (beside, [held, its]) = plane.team("team_b", KIND).await;
    let start = Instant::now();
    let looking = plane.looks_every(MINUTE);
    at(start, 61.0).await;
    assert_eq!(said(&plane.state, &team, &next).await.as_deref(), Some(failed.as_str()));

    plane.cloud(KIND).take_time_to_move();
    plane.holders_fail(&[(&team, &next), (&beside, &held), (&beside, &its)]).await;
    at(start, 123.0).await;
    let (reads, moves) = plane.asked(&team, KIND).await;
    for server in [&failed, &next] {
        assert_eq!(said(&plane.state, &team, server).await, None, "the provider only said yes");
    }
    let claim = claims(&elsewhere, &team, &next).await;
    let other = claims(&elsewhere, &beside, &held).await;
    at(start, 125.0).await;
    assert!(!claim.is_finished(), "nothing changed");
    plane.cloud(KIND).end_move(true);
    assert_eq!(said(&plane.state, &team, &next).await, None, "nobody has read it");
    at(start, 126.5).await;
    assert!(claim.is_finished(), "a claim held on the other control plane is answered at once");
    assert_eq!(claim.await.unwrap(), json!({"changed": true}));
    assert!(!other.is_finished(), "no other team's is");
    for server in [&failed, &next] {
        assert_eq!(said(&plane.state, &team, server).await.as_deref(), Some(next.as_str()));
        let (here, there) = (
            table_for(&plane.state, &team, Some(server)).await.ok().unwrap(),
            table_for(&elsewhere, &team, Some(server)).await.ok().unwrap(),
        );
        assert_eq!(tagged(&plane.state, &here), tagged(&elsewhere, &there), "the same bytes and `ETag`");
    }
    at(start, 179.0).await;
    assert_eq!(plane.asked(&team, KIND).await, (reads + 2, moves), "read no more once it is there");
    looking.abort();
}

#[tokio::test(start_paused = true)]
async fn an_address_that_never_arrives_is_read_ten_times_in_twenty_seconds_and_no_move_asked_for() {
    let plane = Plane::new();
    let (team, [_, next]) = plane.team("team_a", KIND).await;
    let start = Instant::now();
    let looking = plane.looks_every(MINUTE);
    at(start, 61.0).await;
    plane.cloud(KIND).take_time_to_move();
    plane.holders_fail(&[(&team, &next)]).await;
    at(start, 119.0).await;
    let (reads, moves) = plane.asked(&team, KIND).await;
    for (seconds, again) in [(121.0, 0), (122.5, 1), (124.5, 2), (139.0, 9), (140.5, 10), (179.0, 10)] {
        at(start, seconds).await;
        assert_eq!(plane.asked(&team, KIND).await, (reads + 1 + again, moves + 1), "after {seconds} s");
    }
    plane.cloud(KIND).end_move(true);
    at(start, 181.0).await;
    assert_eq!(
        said(&plane.state, &team, &next).await.as_deref(),
        Some(next.as_str()),
        "the next look reads it"
    );
    looking.abort();
}

#[tokio::test(start_paused = true)]
async fn only_a_move_that_a_look_was_said_yes_to_is_followed_by_reads() {
    for lost in [false, true] {
        let plane = Plane::new();
        plane.cloud(KIND).take_time_to_move();
        let (team, [failed, next]) = plane.team("team_a", KIND).await;
        plane.cloud(KIND).end_move(true);
        let start = Instant::now();
        let looking = plane.looks_every(MINUTE);
        at(start, 59.0).await;
        assert_eq!(plane.asked(&team, KIND).await, (0, 1), "turned on, and not read before the next look");
        assert_eq!(said(&plane.state, &team, &next).await, None);
        at(start, 61.0).await;
        assert_eq!(said(&plane.state, &team, &next).await.as_deref(), Some(failed.as_str()));

        plane.holders_fail(&[(&team, &next)]).await;
        let why = if lost {
            ProviderError::Unavailable("the request timed out".to_owned())
        } else {
            ProviderError::Rejected("the address is locked".to_owned())
        };
        plane.cloud(KIND).fail_routing(Some(why));
        at(start, 121.0).await;
        let asked = plane.asked(&team, KIND).await;
        at(start, 179.0).await;
        assert_eq!((asked, plane.asked(&team, KIND).await), ((2, 2), (2, 2)), "lost: {lost}");
        looking.abort();
    }
}

/// Moved in the provider's console, say: an order refused from then on must not be remembered as made while the address
/// was at the holder.
#[tokio::test(start_paused = true)]
async fn an_address_found_gone_from_its_holder_is_told_to_the_team_also_when_its_move_back_is_refused() {
    let plane = Plane::new();
    let (team, [holder, other]) = plane.team("team_a", KIND).await;
    let start = Instant::now();
    let looking = plane.looks_every(MINUTE);
    at(start, 61.0).await;
    let (address, machine) = (plane.address(&team).await, plane.machine(&team, &other).await);
    plane.cloud(KIND).route_address("provider-token", &address, &machine).await.unwrap();
    plane.cloud(KIND).fail_routing(Some(ProviderError::Refused("no floating_ip:update".to_owned())));
    at(start, 119.0).await;
    let claim = claims(&plane.state, &team, &other).await;
    assert_eq!(said(&plane.state, &team, &other).await.as_deref(), Some(holder.as_str()));
    at(start, 120.5).await;
    assert!(claim.is_finished(), "told at once");
    assert_eq!(claim.await.unwrap(), json!({"changed": true}));
    assert_eq!(said(&plane.state, &team, &other).await, None);
    let writes = plane.state.servers.edge_routes_written();
    plane.cloud(KIND).fail_routing(None);
    at(start, 241.0).await;
    let settled = plane.state.servers.edge_routes_written();
    assert!(settled > writes, "it was moved back, and read there");
    at(start, 290.0).await;
    let claim = claims(&plane.state, &team, &other).await;
    at(start, 301.0).await;
    assert_eq!(plane.state.servers.edge_routes_written(), settled, "as it was: nothing is written");
    assert!(!claim.is_finished(), "and nobody is told");
    looking.abort();
}

/// The first team's provider says yes and never moves its address: the second team's in the same cloud, the third's in
/// another and the first's own next one are asked for at the next look all the same, which comes on time.
#[tokio::test(start_paused = true)]
async fn a_team_that_is_read_again_keeps_no_move_waiting_and_holds_nothing_between_two_reads() {
    let plane = Plane::new();
    let (first, [_, next]) = plane.team("team_a", KIND).await;
    let (second, [held, takes]) = plane.team("team_b", KIND).await;
    let (third, [kept, other]) = plane.team("team_c", CloudKind::Vultr).await;
    let places = plane.state.database.edge_places.free();
    let start = Instant::now();
    let looking = plane.looks_every(Duration::from_secs(10));
    at(start, 11.0).await;
    plane.cloud(KIND).take_time_to_move();
    plane
        .holders_fail(&[
            (&first, &next),
            (&second, &held),
            (&second, &takes),
            (&third, &kept),
            (&third, &other),
        ])
        .await;
    at(start, 21.0).await;
    let asked = plane.asked(&first, KIND).await;
    let before = [plane.asked(&second, KIND).await.1, plane.asked(&third, CloudKind::Vultr).await.1];
    for seconds in [21.0, 23.0, 25.0, 27.0] {
        at(start, seconds).await;
        assert_eq!(plane.state.database.edge_places.free(), places, "after {seconds} s");
        let lock =
            tokio::time::timeout(Duration::from_millis(1), plane.state.servers.lock_edge(&first)).await;
        plane.state.servers.unlock_edge(lock.expect("nobody holds the lock").unwrap()).await;
    }
    plane.holders_fail(&[(&first, &next), (&second, &takes), (&third, &other)]).await;
    // The first move failed, so the provider takes another.
    plane.cloud(KIND).end_move(false);
    at(start, 29.0).await;
    assert_eq!(plane.asked(&first, KIND).await, (asked.0 + 4, asked.1));
    at(start, 30.5).await;
    let after = [plane.asked(&second, KIND).await.1, plane.asked(&third, CloudKind::Vultr).await.1];
    assert_eq!(after, before.map(|moves| moves + 1), "asked for on time");
    let (reads, moves) = plane.asked(&first, KIND).await;
    assert_eq!(moves, asked.1 + 1, "and its own next one");
    at(start, 39.0).await;
    let (later, _) = plane.asked(&first, KIND).await;
    assert_eq!(later - reads, 4, "by one at a time, though two moves were said yes to");
    looking.abort();
}

#[tokio::test(start_paused = true)]
async fn a_holder_that_changes_while_the_address_is_read_again_is_followed() {
    let plane = Plane::new();
    let (team, [_, next]) = plane.team("team_a", KIND).await;
    let made = plane.state.clouds(&team);
    let (third, _) =
        made.create_server(plane.cloud(KIND), KIND, &release(&plane.state, &team), None).await.unwrap();
    plane.calls_in(&team, &third.id).await;
    let start = Instant::now();
    let looking = plane.looks_every(MINUTE);
    at(start, 61.0).await;
    plane.cloud(KIND).take_time_to_move();
    plane.holders_fail(&[(&team, &next), (&team, &third.id)]).await;
    at(start, 123.0).await;
    // Another control plane's look chooses the third server, and asks for its move once the first is over.
    let edge = plane.state.servers.edge(&team).await.unwrap().unwrap();
    assert_eq!(edge.holder.as_ref(), Some(&next));
    let chosen = plane.state.servers.choose_edge(&team, edge.revision, Some(&third.id), None).await.unwrap();
    assert!(matches!(chosen, EdgeWritten::Done(_)), "{chosen:?}");
    plane.cloud(KIND).end_move(true);
    at(start, 127.0).await;
    assert_eq!(said(&plane.state, &team, &next).await, None, "it is at a server that is the holder no more");
    let machine = plane.machine(&team, &third.id).await;
    plane.cloud(KIND).route_address("provider-token", &edge.address_id, &machine).await.unwrap();
    plane.cloud(KIND).end_move(true);
    at(start, 128.5).await;
    assert_eq!(said(&plane.state, &team, &next).await.as_deref(), Some(third.id.as_str()));
    looking.abort();
}

/// A call to a provider may take longer than an address is read again for at all.
#[tokio::test(start_paused = true)]
async fn a_read_that_is_never_answered_holds_up_its_own_team_alone() {
    let plane = Plane::with_few_connections();
    let (hangs, [_, spare]) = plane.team("team_a", KIND).await;
    let (moves, [_, next]) = plane.team("team_b", KIND).await;
    let start = Instant::now();
    let looking = plane.looks_every(MINUTE);
    at(start, 61.0).await;
    plane.cloud(KIND).take_time_to_move();
    plane.holders_fail(&[(&hangs, &spare), (&moves, &next)]).await;
    at(start, 121.0).await;
    let (reads, _) = plane.asked(&hangs, KIND).await;
    plane.cloud(KIND).never_answer_for(&plane.address(&hangs).await);
    at(start, 122.5).await;
    assert!(plane.cloud(KIND).keeps_someone_waiting());
    assert_eq!(said(&plane.state, &moves, &next).await, None, "it was read before it arrived");
    plane.cloud(KIND).end_move(true);
    at(start, 124.5).await;
    assert_eq!(said(&plane.state, &moves, &next).await.as_deref(), Some(next.as_str()));
    at(start, 179.0).await;
    assert_eq!(said(&plane.state, &hangs, &spare).await, None);
    assert_eq!(plane.asked(&hangs, KIND).await.0, reads + 1, "no second read of a team beside its first");
    looking.abort();
}

#[tokio::test(start_paused = true)]
async fn a_team_named_while_anothers_read_is_not_answered_is_read_on_time() {
    let plane = Plane::with_few_connections();
    let (hangs, _) = plane.team("team_a", KIND).await;
    let (moves, [holder, _]) = plane.team("team_b", KIND).await;
    plane.cloud(KIND).never_answer_for(&plane.address(&hangs).await);
    let start = Instant::now();
    let (moving, reading) = plane.reads_again();
    moving.send(hangs).unwrap();
    at(start, 3.0).await;
    assert!(plane.cloud(KIND).keeps_someone_waiting());
    moving.send(moves.clone()).unwrap();
    at(start, 5.5).await;
    assert_eq!(said(&plane.state, &moves, &holder).await.as_deref(), Some(holder.as_str()));
    reading.abort();
}

/// Its read may have been answered before the new move was asked for, and be over only after.
#[tokio::test(start_paused = true)]
async fn a_team_named_again_during_its_read_is_read_once_more_whatever_that_one_finds() {
    let plane = Plane::new();
    let (team, _) = plane.team("team_a", KIND).await;
    let (reads, _) = plane.asked(&team, KIND).await;
    let start = Instant::now();
    let (moving, reading) = plane.reads_again();
    plane.cloud(KIND).never_answer_for(&plane.address(&team).await);
    moving.send(team.clone()).unwrap();
    at(start, 3.0).await;
    assert!(plane.cloud(KIND).keeps_someone_waiting());
    moving.send(team.clone()).unwrap();
    at(start, 3.5).await;
    plane.cloud(KIND).answer_after_all();
    at(start, 3.9).await;
    assert_eq!(plane.asked(&team, KIND).await.0, reads + 1, "it found all settled");
    at(start, 30.0).await;
    assert_eq!(plane.asked(&team, KIND).await.0, reads + 2);
    reading.abort();
}
