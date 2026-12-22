//! The edge loop beside a provider that takes a connection and never answers.

use std::sync::Arc;
use std::time::Duration;

use weft_adapter_fakes::{FakeCloud, ManualClock};
use weft_application::AccountAsked;
use weft_domain::{AgentReport, CloudKind, EdgeAsked, MachineId, ServerId, TeamId};
use weft_ports::{Clock, CloudStore, ComputeProvider, EdgeStore, ServerStore};

use super::super::servers::release;
use super::super::tests::{State, state};
use crate::changes::HeldFor;

const TOKEN: &str = "provider-token";

/// A control plane whose teams keep their servers in `hetzner` and `vultr`, and its clock.
struct Plane {
    state: State,
    clock: Arc<ManualClock>,
    clouds: [(CloudKind, Arc<FakeCloud>); 2],
}

impl Plane {
    fn new() -> Self {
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

    fn cloud(&self, kind: CloudKind) -> &FakeCloud {
        &self.clouds.iter().find(|(k, _)| *k == kind).unwrap().1
    }

    async fn calls_in(&self, team: &TeamId, server: &ServerId) {
        let report = AgentReport { edge_ready: true, ..AgentReport::new("0.1.0", Some(4096)) };
        self.state.servers.seen(server, team, &report, self.clock.now()).await.unwrap();
    }

    /// A team with edge mode on in `kind`, and its two servers there, the holder first.
    async fn team(&self, id: &str, kind: CloudKind) -> (TeamId, [ServerId; 2]) {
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
            .find(|m| m.machine.as_ref().map(MachineId::as_str) == address.routed_to.as_deref())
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

#[tokio::test]
async fn an_account_that_never_answers_keeps_no_other_teams_address_in_its_cloud() {
    let plane = Plane::new();
    let hetzner = plane.cloud(CloudKind::Hetzner);
    let (first, servers) = plane.team("team_a", CloudKind::Hetzner).await;
    let (beside, [_, next]) = plane.team("team_b", CloudKind::Hetzner).await;
    hetzner.never_answer_for(&plane.state.edge(&first).get().await.unwrap().unwrap().address_id);
    plane.clock.advance(Duration::from_secs(120));
    for server in &servers {
        plane.calls_in(&first, server).await;
    }
    plane.calls_in(&beside, &next).await;
    let looking = tokio::spawn(crate::edge::run_every(Duration::from_millis(10), plane.state.clone()));
    let next = Some(next);
    until("the address beside it at its new holder", async || {
        plane.routed_to(&beside, CloudKind::Hetzner).await == next
    })
    .await;
    assert!(hetzner.keeps_someone_waiting());
    looking.abort();
}

/// The address of an edge that never came on is no edge's: the loop looks for it all the same, in a cloud where its team
/// has no edge, beside the edge that team has in another.
#[tokio::test]
async fn the_loop_gives_back_an_address_no_edge_holds() {
    let plane = Plane::new();
    let (team, servers) = plane.team("team_a", CloudKind::Vultr).await;
    let hetzner = plane.cloud(CloudKind::Hetzner);
    let account =
        AccountAsked { region: "fra1", max_servers: "5", token: TOKEN, size: None, leave_servers: false };
    plane.state.edge(&team).connect(hetzner, CloudKind::Hetzner, &account).await.unwrap();
    let made = hetzner.create_address(TOKEN, "fra1", "weft-edge_1").await.unwrap();
    let asked = EdgeAsked {
        team: team.clone(),
        cloud: CloudKind::Hetzner,
        label: "weft-edge_1".to_owned(),
        at: plane.clock.now(),
        before: Vec::new(),
        made: Some((made.id, made.address)),
        told: false,
    };
    plane.state.servers.ask_address(&asked).await.unwrap();
    crate::edge::edge_every_team(&plane.state).await;
    assert_eq!(hetzner.addresses().len(), 1, "an edge may still be being recorded with it");
    plane.clock.advance(Duration::from_secs(10 * 60));
    for server in &servers {
        plane.calls_in(&team, server).await;
    }
    let said = crate::edge::edge_every_team(&plane.state).await;
    let said: Vec<String> =
        said.into_iter().flat_map(|(_, told)| told.unwrap()).map(|entry| entry.what).collect();
    assert_eq!(said, [format!("gave {} back to hetzner", made.address)]);
    assert!(hetzner.addresses().is_empty());
    assert_eq!(plane.cloud(CloudKind::Vultr).addresses().len(), 1, "its edge's own stays");
}
