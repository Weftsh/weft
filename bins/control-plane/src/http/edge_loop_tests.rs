//! The edge loop beside a provider, or a server's router, that takes a connection and never answers.

use std::sync::Arc;
use std::time::Duration;

use tokio::sync::Notify;
use weft_adapter_fakes::{CannedProbe, FakeCloud, ManualClock};
use weft_application::AccountAsked;
use weft_domain::{
    AgentReport, CloudKind, EnvTarget, Found, Placement, ProjectId, ServerId, Standing, TeamId, Timestamp,
};
use weft_ports::{Clock, CloudStore, EdgeStore, ProviderError, ServerStore, UptimeProbe};
use weft_testkit::{heard_on_every_thread, traced_through};

use super::super::servers::release;
use super::super::tests::{State, state};
use crate::changes::HeldFor;

const TOKEN: &str = "provider-token";

/// A control plane whose teams keep their servers in `hetzner` and `vultr`, and its clock.
pub(in crate::http) struct Plane {
    pub(in crate::http) state: State,
    pub(in crate::http) clock: Arc<ManualClock>,
    clouds: [(CloudKind, Arc<FakeCloud>); 2],
}

impl Plane {
    pub(in crate::http) fn new() -> Self {
        let clouds =
            [CloudKind::Hetzner, CloudKind::Vultr].map(|k| (k, Arc::new(FakeCloud::for_token(TOKEN))));
        let clock = Arc::new(ManualClock::at(1_000_000));
        let mut state = state();
        state.clock = clock.clone();
        for (kind, cloud) in &clouds {
            state = state.with_cloud(*kind, Arc::clone(cloud));
        }
        Self { state, clock, clouds }
    }

    pub(in crate::http) fn cloud(&self, kind: CloudKind) -> &FakeCloud {
        &self.clouds.iter().find(|(k, _)| *k == kind).unwrap().1
    }

    pub(in crate::http) async fn calls_in(&self, team: &TeamId, server: &ServerId) {
        let report = AgentReport { edge_ready: true, ..AgentReport::new("0.1.0", Some(4096)) };
        self.state.servers.seen(server, team, &report, self.clock.now()).await.unwrap();
    }

    /// A team with edge mode on in `kind`, and its two servers there, the holder first.
    pub(in crate::http) async fn team(&self, id: &str, kind: CloudKind) -> (TeamId, [ServerId; 2]) {
        let team = TeamId::parse(id).unwrap();
        let clouds = self.state.clouds(&team);
        let account =
            AccountAsked { region: "fra1", max_servers: "5", token: TOKEN, size: None, leave_servers: false };
        self.state.edge(&team).connect(self.cloud(kind), kind, &account).await.unwrap();
        for _ in 0..2 {
            let release = release(&self.state, &team);
            let (made, _) = clouds.create_server(self.cloud(kind), kind, &release, None).await.unwrap();
            self.calls_in(&team, &made.id).await;
        }
        let edge = self.state.edge(&team).enable(self.cloud(kind), kind).await.unwrap();
        (team, [edge.holder.unwrap(), edge.standby.unwrap()])
    }

    async fn holder(&self, team: &TeamId) -> Option<ServerId> {
        self.state.edge(team).get().await.unwrap().unwrap().holder
    }

    /// The server `team`'s address is routed to at its provider.
    async fn routed_to(&self, team: &TeamId, kind: CloudKind) -> Option<ServerId> {
        let edge = self.state.edge(team).get().await.unwrap().unwrap();
        let address = self.cloud(kind).addresses().into_iter().find(|a| a.id == edge.address_id).unwrap();
        let made = self.state.clouds.servers(team).await.unwrap();
        made.into_iter()
            .find(|m| m.machine.as_ref().map(|id| id.as_str()) == address.routed_to.as_deref())
            .map(|m| m.id)
    }
}

/// One look at every team's edge, long after the control plane started. These servers never said where they are reached,
/// so no router is asked.
async fn look_once(state: &State) {
    let started = Timestamp::from_millis(0);
    let _ = crate::edge::edge_every_team(state, &CannedProbe::default(), started).await;
}

/// Waits until `seen` answers yes, twenty seconds at most.
async fn until(what: &str, mut seen: impl AsyncFnMut() -> bool) {
    let looking = async {
        while !seen().await {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    };
    tokio::time::timeout(Duration::from_secs(20), looking).await.expect(what);
}

#[tokio::test]
async fn a_provider_that_hangs_keeps_no_team_waiting_for_a_new_holder_and_no_other_clouds_address() {
    let plane = Plane::new();
    let hetzner = plane.cloud(CloudKind::Hetzner);
    let (first, _) = plane.team("team_a", CloudKind::Hetzner).await;
    let (beside, [failed, next]) = plane.team("team_b", CloudKind::Hetzner).await;
    let (elsewhere, [_, other]) = plane.team("team_c", CloudKind::Vultr).await;
    hetzner.never_answer_for(&plane.state.edge(&first).get().await.unwrap().unwrap().address_id);
    let looking = tokio::spawn(crate::edge::run_every(
        Duration::from_millis(10),
        plane.state.clone(),
        CannedProbe::default(),
        plane.clock.now(),
    ));
    until("the first team's address is asked for", async || hetzner.keeps_someone_waiting()).await;
    assert_eq!(plane.holder(&beside).await, Some(failed), "a holder that calls in is kept");

    let told = plane.state.changes.hold(&beside, &next, HeldFor::Work, Duration::from_secs(20));
    plane.clock.advance(Duration::from_secs(120));
    plane.calls_in(&beside, &next).await;
    plane.calls_in(&elsewhere, &other).await;
    let (next, other) = (Some(next), Some(other));
    until("a new holder where the cloud hangs", async || plane.holder(&beside).await == next).await;
    assert!(told.again(None).await.is_some(), "its servers and names are told");
    until("the other cloud's address at the new holder", async || {
        plane.holder(&elsewhere).await == other
            && plane.routed_to(&elsewhere, CloudKind::Vultr).await == other
    })
    .await;
    looking.abort();
}

/// With two locks in all, as on a database that allows six connections, there is one place for looks, and one that hangs
/// holds it: the other lock stays free for what people ask, and a new holder is chosen all the same.
#[tokio::test]
async fn looks_at_edges_take_no_more_places_than_their_share_of_the_locks() {
    let mut plane = Plane::new();
    plane.state.database.edge_places = crate::edge::EdgePlaces::among(2);
    let vultr = plane.cloud(CloudKind::Vultr);
    let (slow, _) = plane.team("team_a", CloudKind::Vultr).await;
    let (team, [held, next]) = plane.team("team_b", CloudKind::Hetzner).await;
    let look = || {
        let state = plane.state.clone();
        tokio::spawn(async move { look_once(&state).await })
    };
    vultr.never_answer_for(&plane.state.edge(&slow).get().await.unwrap().unwrap().address_id);
    let hanging = look();
    until("the slow team's address is asked for", async || vultr.keeps_someone_waiting()).await;
    assert_eq!(plane.state.database.edge_places.free(), 0);

    plane.clock.advance(Duration::from_secs(120));
    plane.calls_in(&team, &next).await;
    let looking = look();
    let next = Some(next);
    until("a new holder, for which no place is needed", async || plane.holder(&team).await == next).await;
    assert_eq!(plane.routed_to(&team, CloudKind::Hetzner).await, Some(held), "it waits for the place");
    hanging.abort();
    until("its address there, once the place is free", async || {
        plane.routed_to(&team, CloudKind::Hetzner).await == next
    })
    .await;
    looking.abort();
}

/// Such as another control plane's, whose provider call hangs: the lock is a connection to the database.
#[tokio::test]
async fn a_look_at_an_address_at_rest_ends_while_someone_else_holds_the_teams_edge_lock() {
    let plane = Plane::new();
    let (team, [holder, _]) = plane.team("team_a", CloudKind::Hetzner).await;
    look_once(&plane.state).await;
    let edge = async || plane.state.edge(&team).get().await.unwrap().unwrap();
    assert_eq!(edge().await.rests_at(), Some(&holder));
    let asked = async || plane.cloud(CloudKind::Hetzner).asked_of_address(&edge().await.address_id).0;
    let (before, held) = (asked().await, plane.state.servers.lock_edge(&team).await.unwrap());
    tokio::time::timeout(Duration::from_secs(20), look_once(&plane.state))
        .await
        .expect("it waits for nobody");
    plane.state.servers.unlock_edge(held).await;
    assert_eq!(asked().await, before + 1);
}

#[tokio::test]
async fn a_provider_that_is_unavailable_is_asked_once_a_pass_and_the_log_names_the_team() {
    heard_on_every_thread();
    let plane = Plane::new();
    let (team, _) = plane.team("team_a", CloudKind::Hetzner).await;
    look_once(&plane.state).await;
    let id = plane.state.edge(&team).get().await.unwrap().unwrap().address_id;
    let cloud = plane.cloud(CloudKind::Hetzner);
    cloud.fail_asking(Some(ProviderError::Unavailable("the request timed out".to_owned())));
    let (before, _) = cloud.asked_of_address(&id);
    let started = Timestamp::from_millis(0);
    let ((), said) = traced_through(async {
        crate::edge::say(crate::edge::edge_every_team(&plane.state, &CannedProbe::default(), started).await);
    })
    .await;
    assert_eq!(cloud.asked_of_address(&id).0, before + 1);
    assert_eq!(said.len(), 1, "{said:?}");
    assert_eq!((said[0].level.as_str(), said[0].fields["team"].as_str()), ("ERROR", "team_a"));
    assert!(said[0].fields["error"].contains("the request timed out"), "{said:?}");
}

#[tokio::test]
async fn a_third_server_that_takes_the_address_was_told_what_to_pass_on_before() {
    let plane = Plane::new();
    let kind = CloudKind::Hetzner;
    let (team, _) = plane.team("team_a", kind).await;
    let release = release(&plane.state, &team);
    let (third, _) =
        plane.state.clouds(&team).create_server(plane.cloud(kind), kind, &release, None).await.unwrap();
    plane.calls_in(&team, &third.id).await;
    // What the third server's router serves by until its agent fetches another table.
    let table = super::super::routing_table::table_for(&plane.state, &team, Some(&third.id)).await;
    let served_by = table.ok().unwrap().edge;
    plane.clock.advance(Duration::from_secs(120));
    plane.calls_in(&team, &third.id).await;
    look_once(&plane.state).await;
    assert_eq!(plane.holder(&team).await.as_ref(), Some(&third.id));
    assert_eq!(plane.routed_to(&team, kind).await.as_ref(), Some(&third.id));
    assert!(served_by.is_some(), "the address is routed to a server whose router was given no edge part");
}

/// The teams' rows are read together, and each team is judged by its own alone: in the first, two servers call, of which
/// the one with more room is not the first by its id; in the second, none does.
#[tokio::test]
async fn no_teams_servers_decide_who_holds_anothers_address() {
    let plane = Plane::new();
    let kind = CloudKind::Hetzner;
    let (fit, _) = plane.team("team_a", kind).await;
    let (failing, [failed, gone]) = plane.team("team_b", kind).await;
    let mut more = Vec::new();
    for _ in 0..2 {
        let release = release(&plane.state, &fit);
        let clouds = plane.state.clouds(&fit);
        more.push(clouds.create_server(plane.cloud(kind), kind, &release, None).await.unwrap().0.id);
    }
    plane.clock.advance(Duration::from_secs(120));
    for server in &more {
        plane.calls_in(&fit, server).await;
    }
    more.sort();
    let [full, roomy] = [more[0].clone(), more[1].clone()];
    for (project, server, memory_mb) in
        [("prj_a", &full, 1_024), ("prj_b", &failed, 64), ("prj_c", &gone, 64)]
    {
        let placement = Placement {
            project: ProjectId::parse(project).unwrap(),
            environment: EnvTarget::Production,
            server: server.clone(),
            memory_mb,
            placed_at: plane.clock.now(),
        };
        plane.state.servers.place(placement).await.unwrap();
    }
    look_once(&plane.state).await;
    let pair = async |team: &TeamId| {
        let edge = plane.state.edge(team).get().await.unwrap().unwrap();
        (edge.holder, edge.standby)
    };
    assert_eq!(pair(&fit).await, (Some(roomy), Some(full)));
    assert_eq!(
        pair(&failing).await,
        (None, None),
        "neither {failed} nor {gone} calls, and no other is its own"
    );
}

/// Its row is read as any other's: a holder nobody finds would be replaced as one that is gone, and why would be lost.
#[tokio::test]
async fn a_retired_holder_is_replaced_on_the_same_pass_and_the_log_says_that_it_left() {
    let plane = Plane::new();
    let (team, [old, next]) = plane.team("team_a", CloudKind::Hetzner).await;
    let servers = &plane.state.servers;
    assert!(servers.stand(&old, Standing::Active, Standing::Draining, false).await.unwrap());
    assert!(servers.retire(&old).await.unwrap());
    let looked =
        crate::edge::edge_every_team(&plane.state, &CannedProbe::default(), Timestamp::from_millis(0)).await;
    assert_eq!(plane.holder(&team).await, Some(next));
    let wrote: Vec<_> = looked.into_iter().flat_map(|(_, told)| told.unwrap()).collect();
    assert_eq!(wrote.len(), 1, "{wrote:?}");
    let (said, why) = (&wrote[0], format!("{old} is leaving the pool"));
    assert!(said.what.contains(&why) || said.why.contains(&why), "{said:?}");
}

/// The reads for all teams are one: where it fails, no team's servers are chosen, it is said once, and every provider is
/// asked all the same.
#[tokio::test]
async fn servers_that_cannot_be_read_are_no_teams_failure_and_the_provider_is_asked_all_the_same() {
    heard_on_every_thread();
    let plane = Plane::new();
    let kind = CloudKind::Hetzner;
    let (team, [_, next]) = plane.team("team_a", kind).await;
    let (beside, [_, other]) = plane.team("team_b", kind).await;
    look_once(&plane.state).await;
    let before = plane.state.servers.edges().await.unwrap();
    // Both holders have failed: a team that is looked at is written.
    plane.clock.advance(Duration::from_secs(120));
    plane.calls_in(&team, &next).await;
    plane.calls_in(&beside, &other).await;
    plane.state.servers.fail_list(&team, true);
    let started = Timestamp::from_millis(0);
    let ((), said) = traced_through(async {
        crate::edge::say(crate::edge::edge_every_team(&plane.state, &CannedProbe::default(), started).await);
    })
    .await;
    assert_eq!(said.len(), 1, "{said:?}");
    assert!(said[0].level == "ERROR" && !said[0].fields.contains_key("team"), "{said:?}");
    assert!(said[0].fields["error"].contains("the fake servers were told to fail"), "{said:?}");
    let asked = || plane.cloud(kind).asked_of_address(&before[0].address_id).0;
    let so_far = asked();
    let every = Duration::from_millis(10);
    let probe = CannedProbe::default();
    let looking = tokio::spawn(crate::edge::run_every(every, plane.state.clone(), probe, started));
    until("the provider is asked", async || asked() > so_far).await;
    assert_eq!(plane.state.servers.edges().await.unwrap(), before, "nothing is written");
    plane.state.servers.fail_list(&team, false);
    let (next, other) = (Some(next), Some(other));
    until("both have a new holder", async || {
        plane.holder(&team).await == next && plane.holder(&beside).await == other
    })
    .await;
    looking.abort();
}

/// Routers of which one takes the question and never answers, and the others refuse it.
struct NeverAnswers {
    at: &'static str,
    asked: Arc<Notify>,
}

impl UptimeProbe for NeverAnswers {
    async fn check(&self, url: &str) -> Found {
        if url == self.at {
            self.asked.notify_one();
            std::future::pending::<()>().await;
        }
        Found::Failed { why: "connection refused".to_owned(), took_ms: 1 }
    }
}

#[tokio::test]
async fn a_router_that_never_answers_keeps_no_other_team_waiting_and_holds_nothing() {
    let plane = Plane::new();
    let kind = CloudKind::Hetzner;
    let (silent, [kept, beside]) = plane.team("team_a", kind).await;
    let (team, [failed, next]) = plane.team("team_b", kind).await;
    // Each holder says where it is reached; two minutes later, only the standbys have called again.
    let later = plane.clock.now().plus(Duration::from_secs(120));
    for (team, server, address, at) in [
        (&silent, &kept, "203.0.113.1", plane.clock.now()),
        (&team, &failed, "203.0.113.2", plane.clock.now()),
        (&silent, &beside, "203.0.113.3", later),
        (&team, &next, "203.0.113.4", later),
    ] {
        let address = Some(address.parse().unwrap());
        let report = AgentReport { edge_ready: true, address, ..AgentReport::new("0.1.0", Some(4096)) };
        plane.state.servers.seen(server, team, &report, at).await.unwrap();
    }
    let told = plane.state.changes.hold(&team, &next, HeldFor::Work, Duration::from_secs(20));
    let asked = Arc::new(Notify::new());
    let probe = NeverAnswers { at: "http://203.0.113.1/", asked: Arc::clone(&asked) };
    let every = Duration::from_millis(10);
    let looking = tokio::spawn(crate::edge::run_every(every, plane.state.clone(), probe, plane.clock.now()));
    // In its first minute the control plane asks nobody; after it, both holders' routers.
    plane.clock.advance(Duration::from_secs(120));
    tokio::time::timeout(Duration::from_secs(20), asked.notified())
        .await
        .expect("the silent router is asked");
    let next = Some(next);
    until("the other team's new holder", async || plane.holder(&team).await == next).await;
    assert!(told.again(None).await.is_some(), "its servers and names are told");
    until("its address there", async || plane.routed_to(&team, kind).await == next).await;
    assert_eq!(plane.holder(&silent).await, Some(kept), "still waited for");
    let held = tokio::time::timeout(Duration::from_secs(20), plane.state.servers.lock_edge(&silent)).await;
    plane.state.servers.unlock_edge(held.expect("no lock is held meanwhile").unwrap()).await;
    looking.abort();
}
