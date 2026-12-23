//! The edge loop beside a provider that takes a connection and never answers.

use std::sync::Arc;
use std::time::Duration;

use weft_adapter_fakes::{FakeCloud, ManualClock};
use weft_application::AccountAsked;
use weft_domain::{AgentReport, CloudKind, ServerId, TeamId};
use weft_ports::{Clock, CloudStore, ServerStore};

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
    let looking = tokio::spawn(crate::edge::run_every(Duration::from_millis(10), plane.state.clone()));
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
        tokio::spawn(async move { crate::edge::edge_every_team(&state).await })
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
    let _ = crate::edge::edge_every_team(&plane.state).await;
    assert_eq!(plane.holder(&team).await.as_ref(), Some(&third.id));
    assert_eq!(plane.routed_to(&team, kind).await.as_ref(), Some(&third.id));
    assert!(served_by.is_some(), "the address is routed to a server whose router was given no edge part");
}
