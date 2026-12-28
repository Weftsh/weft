//! Which of a team's servers have a part in its edge, in the routing tables they are given (decision 0086,
//! `specs/tla/EdgeAddress.tla`): each that may come to hold the address, before it does.

use std::collections::BTreeSet;
use std::net::IpAddr;
use std::pin::pin;
use std::task::{Context, Waker};
use std::time::Duration;

use weft_adapter_fakes::CannedProbe;
use weft_contracts::{EdgeAt, EdgePass, LARGE_TABLE, RoutingTable};
use weft_domain::{
    AgentReport, CloudKind, CloudServer, EnvTarget, MachineId, Placement, ProjectId, Revision, RevisionId,
    RevisionStatus, ServerId, ServerLabel, Standing, TeamId, Timestamp,
};
use weft_ports::{Clock, CloudStore, DeploymentStore, EdgeStore, EdgeWritten, ProviderError, ServerStore};

use super::super::edge::loop_tests::Plane;
use super::super::routing_table::{table_for, tagged};

const KIND: CloudKind = CloudKind::Hetzner;

fn id(server: &str) -> ServerId {
    ServerId::parse(server).unwrap()
}

/// Where the server that joined as number `n` is.
fn at(n: u8) -> IpAddr {
    IpAddr::from([198, 51, 100, n])
}

fn key(n: u8) -> String {
    format!("ed25519:{n:064x}")
}

/// What the agent of the server that joined as number `n` says: that it is at `at(n)`, that its router proves itself
/// with `key(n)`, and that it can add the address to its server.
fn says(n: u8) -> AgentReport {
    AgentReport {
        address: Some(at(n)),
        router_key: Some(key(n)),
        edge_ready: true,
        ..AgentReport::new("0.1.0", Some(4096))
    }
}

impl Plane {
    async fn says(&self, team: &TeamId, server: &ServerId, report: &AgentReport) {
        assert!(self.state.servers.seen(server, team, report, self.clock.now()).await.unwrap());
    }

    /// A server Weft made for `team` in `region` of its account with `kind`, whose agent called with `report`.
    async fn joins(
        &self,
        team: &TeamId,
        name: &str,
        (kind, region): (CloudKind, &str),
        report: &AgentReport,
    ) {
        let made = CloudServer {
            id: id(name),
            team: team.clone(),
            kind,
            machine: Some(MachineId::parse(&format!("m-{name}")).unwrap()),
            region: region.to_owned(),
            created_at: Timestamp::from_millis(0),
            size: None,
            price: None,
        };
        self.state.clouds.created(made).await.unwrap();
        self.says(team, &id(name), report).await;
    }

    /// A team with edge mode on, whose holder and standby are servers 1 and 2.
    async fn edge(&self, team: &str) -> (TeamId, [ServerId; 2]) {
        let (team, pair) = self.team(team, KIND).await;
        for (n, server) in (1..).zip(&pair) {
            self.says(&team, server, &says(n)).await;
        }
        (team, pair)
    }

    /// The app `name` of `team`, live, its production on `server`: its project.
    async fn app(&self, team: &TeamId, name: &str, server: &ServerId) -> ProjectId {
        let new = weft_application::NewProject {
            name: name.to_owned(),
            repo: format!("acme/{name}"),
            root_directory: None,
            production_branch: None,
            dockerfile_path: None,
            node_version: None,
        };
        let project: ProjectId = self.state.projects().create(team, &new).await.unwrap().id;
        let revision = Revision {
            id: RevisionId::parse(&format!("rev_{name}")).unwrap(),
            project: project.clone(),
            branch: "main".to_owned(),
            environment: EnvTarget::Production,
            commit: None,
            commit_message: None,
            status: RevisionStatus::Ready,
            failure: None,
            warnings: Vec::new(),
            running: None,
            smoke: None,
            github: None,
            promoted_from: None,
            stops: 0,
            removed: None,
            created_at: Timestamp::from_millis(1),
        };
        let live = revision.id.clone();
        self.state.deployments.add_revision(revision).await.unwrap();
        self.state.deployments().promote(&project, &live).await.unwrap();
        let placement = Placement {
            project: project.clone(),
            environment: EnvTarget::Production,
            server: server.clone(),
            memory_mb: 512,
            placed_at: Timestamp::from_millis(0),
        };
        self.state.servers.place(placement).await.unwrap();
        project
    }

    async fn table(&self, team: &TeamId, server: &ServerId) -> RoutingTable {
        table_for(&self.state, team, Some(server)).await.ok().unwrap()
    }
}

/// The servers `table` believes about a visitor, by id.
fn believed(table: &RoutingTable) -> Vec<&str> {
    table.forwarding.iter().map(|server| server.id.as_str()).collect()
}

/// The third server has what the standby has, and every server of the team believes all three, while nothing has failed
/// yet; one that may never hold the address has no part and is believed by none.
#[tokio::test]
async fn each_server_that_may_hold_the_address_has_a_standbys_part_and_every_server_believes_it() {
    let plane = Plane::new();
    let (team, [holder, standby]) = plane.edge("team_a").await;
    plane.edge("team_b").await;
    let third = id("srv_x3");
    plane.joins(&team, "srv_x3", (KIND, "fra1"), &says(3)).await;
    let [ssh, previews, away, unready] = ["srv_x4", "srv_x5", "srv_x6", "srv_x7"].map(id);
    plane.says(&team, &ssh, &says(4)).await;
    plane.joins(&team, "srv_x5", (KIND, "fra1"), &says(5)).await;
    let preview = |server: &ServerId| {
        let (server, team, servers) = (server.clone(), team.clone(), plane.state.servers.clone());
        let labels = BTreeSet::from([ServerLabel::parse("preview").unwrap()]);
        async move { assert!(servers.label(&team, &server, labels).await.unwrap()) }
    };
    preview(&previews).await;
    plane.joins(&team, "srv_x6", (KIND, "ash"), &says(6)).await;
    plane.joins(&team, "srv_x7", (KIND, "fra1"), &AgentReport { edge_ready: false, ..says(7) }).await;
    plane.app(&team, "shop", &ssh).await;

    let role = plane.table(&team, &standby).await.edge.unwrap();
    let hosts: Vec<EdgePass> = role.passes.iter().map(|pass| EdgePass::to(&*pass.host, at(4))).collect();
    assert_eq!((role.passes.len(), &role.passes), (2, &hosts), "shop's own name and its branch's");
    let parts = [&holder, &standby, &third];
    for server in parts.into_iter().chain([&ssh, &previews, &away, &unready]) {
        let table = plane.table(&team, server).await;
        assert_eq!(table.edge.as_ref(), parts.contains(&server).then_some(&role), "{server}'s part");
        let others: Vec<&ServerId> = parts.into_iter().filter(|other| *other != server).collect();
        assert_eq!(believed(&table), others.iter().map(|id| id.as_str()).collect::<Vec<_>>(), "by {server}");
        assert_eq!(table.forwarders.len(), others.len(), "by {server}, at their addresses");
        for (n, other) in (1..).zip(parts).filter(|(_, other)| *other != server) {
            let router = table.routers.iter().find(|router| router.id == other.as_str());
            assert_eq!(
                router.map(|router| router.router_key.clone()),
                Some(key(n)),
                "{other}'s, for {server}"
            );
        }
    }

    plane.clock.advance(Duration::from_secs(120));
    assert_eq!(
        plane.table(&team, &third).await.edge.as_ref(),
        Some(&role),
        "its agent out of reach, it keeps it"
    );
    preview(&standby).await;
    preview(&third).await;
    assert_eq!(plane.table(&team, &standby).await.edge.as_ref(), Some(&role), "the edge names it still");
    assert_eq!(plane.table(&team, &third).await.edge, None, "it may not hold the address any more");
    assert_eq!(believed(&plane.table(&team, &ssh).await), [holder.as_str(), standby.as_str()]);
}

/// Where the provider was read to have the address is for every server to know, also one with no part in the edge: its
/// router asks for its apps' certificates too (decision 0210).
#[tokio::test]
async fn every_servers_table_says_where_the_address_was_read_and_none_before() {
    let plane = Plane::new();
    let cloud = plane.cloud(KIND);
    cloud.take_time_to_move();
    let (team, [holder, standby]) = plane.edge("team_a").await;
    let ssh = id("srv_x3");
    plane.says(&team, &ssh, &says(3)).await;
    let without = TeamId::parse("team_b").unwrap();
    plane.says(&without, &id("srv_b"), &says(4)).await;
    let probe = CannedProbe::default();
    let look = || crate::edge::edge_every_team(&plane.state, &probe, Timestamp::from_millis(0));
    let edge = plane.state.servers.edge(&team).await.unwrap().unwrap();
    let say = async |server: Option<&ServerId>, when: &str| {
        let said = EdgeAt { address: edge.address, server: server.map(ToString::to_string) };
        for asking in [&holder, &standby, &ssh] {
            assert_eq!(plane.table(&team, asking).await.edge_at.as_ref(), Some(&said), "{asking}'s {when}");
        }
    };
    say(None, "as it is turned on").await;
    look().await;
    say(None, "after a read that found it at no server").await;
    cloud.end_move(true);
    say(None, "once it is there and nothing has read it").await;
    look().await;
    say(Some(&holder), "once it was read").await;
    assert_eq!(table_for(&plane.state, &team, None).await.ok().unwrap().edge_at, None, "no server asks");
    assert_eq!(plane.table(&without, &id("srv_b")).await.edge_at, None, "a team with no edge");
    plane.state.edge(&team).disable().await.unwrap();
    assert_eq!(plane.table(&team, &holder).await.edge_at, None, "turned off");
}

/// The third server takes the address and starts draining between two reads of its table, which is then either one from
/// before it drained or one that says the edge names it: never one that takes its part away
/// (`EdgeAddressToldMC.must-fail-edgefirst`).
#[tokio::test]
async fn a_server_that_takes_the_address_and_drains_as_its_table_is_read_keeps_its_part() {
    let plane = Plane::new();
    let (team, [holder, standby]) = plane.edge("team_a").await;
    let third = id("srv_x3");
    plane.joins(&team, "srv_x3", (KIND, "fra1"), &says(3)).await;
    let revision = plane.state.servers.edge(&team).await.unwrap().unwrap().revision;
    let (of, takes) = (team.clone(), third.clone());
    plane.state.servers.after_the_next_look(move |servers| {
        let change = pin!(async {
            let taken = servers.choose_edge(&of, revision, Some(&takes), Some(&standby)).await.unwrap();
            assert!(matches!(taken, EdgeWritten::Done(_)), "{takes} takes it from {holder}");
            assert!(servers.stand(&takes, Standing::Active, Standing::Draining, false).await.unwrap());
        });
        // The fake answers at once.
        assert!(change.poll(&mut Context::from_waker(Waker::noop())).is_ready());
    });
    assert!(plane.table(&team, &third).await.edge.is_some(), "the address is routed to it");
}

/// The holder drains and its provider does not answer: visitors arrive at it still, so its table passes them on, and every
/// server of the team believes it, until a pass has read the address at the server that took over.
#[tokio::test]
async fn a_draining_holder_passes_visitors_on_until_the_provider_has_moved_the_address() {
    let plane = Plane::new();
    let (team, [holder, next]) = plane.edge("team_a").await;
    let (ssh, cloud) = (id("srv_x3"), plane.cloud(KIND));
    plane.says(&team, &ssh, &says(3)).await;
    plane.app(&team, "shop", &ssh).await;
    let before = plane.table(&team, &holder).await.edge;
    assert!(before.as_ref().is_some_and(|role| role.passes.len() == 2), "{before:?}");
    cloud.fail_routing(Some(ProviderError::Unavailable("the request timed out".to_owned())));
    let drained = plane.state.servers.stand(&holder, Standing::Active, Standing::Draining, false).await;
    assert!(drained.unwrap());
    let probe = CannedProbe::default();
    let look = || crate::edge::edge_every_team(&plane.state, &probe, Timestamp::from_millis(0));
    for _ in 0..3 {
        assert!(look().await.iter().any(|(_, told)| told.is_err()), "the provider does not answer");
        for (asking, other) in [(&holder, &next), (&next, &holder)] {
            let table = plane.table(&team, asking).await;
            assert_eq!((&table.edge, believed(&table)), (&before, vec![other.as_str()]), "{asking}'s");
        }
        assert_eq!(believed(&plane.table(&team, &ssh).await), [holder.as_str(), next.as_str()]);
    }
    cloud.fail_routing(None);
    look().await;
    look().await;
    assert_eq!(plane.table(&team, &holder).await.edge, None, "the address is at {next}");
    assert_eq!(plane.table(&team, &next).await.edge, before);
    assert_eq!(believed(&plane.table(&team, &next).await), Vec::<&str>::new());
    assert_eq!(believed(&plane.table(&team, &ssh).await), [next.as_str()]);
}

/// How often a table is read from the team's servers, its edge and the servers made for it.
#[tokio::test]
async fn a_table_reads_a_teams_servers_and_its_edge_once_each() {
    let plane = Plane::new();
    let state = &plane.state;
    let reads = async |team: &TeamId, server: &ServerId| {
        let before = state.servers.looks() + state.clouds.looks();
        plane.table(team, server).await;
        state.servers.looks() + state.clouds.looks() - before
    };
    let without = TeamId::parse("team_b").unwrap();
    plane.says(&without, &id("srv_b"), &says(7)).await;
    assert_eq!(reads(&without, &id("srv_b")).await, 2, "no more than before for a team without an edge");
    let (team, [holder, _]) = plane.edge("team_a").await;
    assert_eq!(reads(&team, &holder).await, 3, "and one more for a team with one: which servers Weft made");
}

/// A server of ten passes on nine tenths of the hundred apps, whether it holds the address or may come to.
#[tokio::test]
async fn the_table_of_each_of_ten_servers_with_a_hundred_projects_is_far_from_large() {
    let plane = Plane::new();
    let (team, [holder, standby]) = plane.edge("team_a").await;
    let mut servers = vec![holder.clone(), standby];
    for n in 3..=10 {
        plane.joins(&team, &format!("srv_n{n}"), (KIND, "fra1"), &says(n)).await;
        servers.push(id(&format!("srv_n{n}")));
    }
    for (n, server) in (0..100).zip(servers.iter().cycle()) {
        plane.app(&team, &format!("app{n}"), server).await;
    }
    let mut sizes = Vec::new();
    for server in &servers {
        sizes.push(tagged(&plane.state, &plane.table(&team, server).await).0.len());
    }
    assert!(sizes.iter().all(|bytes| bytes * 100 < LARGE_TABLE), "{sizes:?}");
}

#[path = "routing_edge_moves_tests.rs"]
mod moves;
