use std::collections::BTreeSet;
use std::sync::Mutex;
use std::task::Poll;
use std::time::Duration;

use weft_adapter_fakes::{
    ManualClock, MemoryActivity, MemoryDomains, MemoryProjects, MemoryRollouts, MemoryServers, SequentialIds,
};
use weft_domain::{
    AccessPolicy, AgentReport, CustomDomain, EnvTarget, Firewall, FreezePolicy, MoveEvent, MovePhase,
    ProjectId, ProjectSlug, RepoRef, Standing,
};
use weft_ports::{MoveStore, ServerStore, SpreadStore};
use weft_testkit::block_on;

use super::*;
use crate::moving::Moving;

/// Answers only the URLs a test lets answer, and remembers every URL it was asked.
#[derive(Default)]
struct Routers {
    answering: Mutex<BTreeSet<String>>,
    asked: Mutex<Vec<String>>,
    /// How many must be asked before any answers or gives up: all of them, where they are asked side by side.
    together: Mutex<usize>,
}

impl UptimeProbe for Routers {
    async fn check(&self, url: &str) -> Found {
        self.asked.lock().unwrap().push(url.to_owned());
        let (mut polls, together) = (0, *self.together.lock().unwrap());
        std::future::poll_fn(|_| {
            polls += 1;
            assert!(polls < 1_000, "each router is asked only once the one before it is given up on");
            if self.asked.lock().unwrap().len() < together { Poll::Pending } else { Poll::Ready(()) }
        })
        .await;
        if self.answering.lock().unwrap().contains(url) {
            Found::Answered { status: 404, took_ms: 4 }
        } else {
            Found::Failed { why: "connection timed out".to_owned(), took_ms: 5_000 }
        }
    }
}

struct World {
    team: TeamId,
    servers: MemoryServers,
    projects: MemoryProjects,
    activity: MemoryActivity,
    domains: MemoryDomains,
    routers: Routers,
    clock: ManualClock,
    started: Timestamp,
    rollouts: MemoryRollouts,
}

fn server(id: &str) -> ServerId {
    ServerId::parse(id).unwrap()
}

impl World {
    fn new() -> Self {
        Self {
            team: TeamId::first(),
            servers: MemoryServers::default(),
            projects: MemoryProjects::default(),
            activity: MemoryActivity::default(),
            domains: MemoryDomains::default(),
            routers: Routers::default(),
            clock: ManualClock::at(1_000_000),
            started: Timestamp::from_millis(0),
            rollouts: MemoryRollouts::default(),
        }
    }

    fn failing_over(
        &self,
    ) -> FailingOver<
        '_,
        MemoryServers,
        MemoryProjects,
        MemoryActivity,
        MemoryDomains,
        Routers,
        ManualClock,
        MemoryRollouts,
    > {
        FailingOver {
            servers: &self.servers,
            projects: &self.projects,
            activity: &self.activity,
            domains: &self.domains,
            published: false,
            probe: &self.routers,
            clock: &self.clock,
            started: self.started,
            rollouts: &self.rollouts,
        }
    }

    fn pass(&self) -> Vec<FailedOver> {
        block_on(self.failing_over().pass()).unwrap()
    }

    /// One of the team's servers with 1 GB, reached at `address` when it has one, calling in now.
    fn calls(&self, id: &str, address: Option<&str>) {
        let mut report = AgentReport::new("0.1.0", Some(1024));
        report.address = address.map(|a| a.parse().unwrap());
        block_on(self.servers.seen(&server(id), &self.team, &report, self.clock.now())).unwrap();
    }

    /// Project `name`'s `environment`, placed on `on` with 512 MB.
    fn runs(&self, name: &str, environment: EnvTarget, on: &str) {
        let project = Project {
            id: ProjectId::parse(name).unwrap(),
            team: self.team.clone(),
            name: ProjectSlug::parse(name).unwrap(),
            repo: RepoRef::parse("acme/shop").unwrap(),
            root: None,
            access: AccessPolicy::default(),
            freeze: FreezePolicy::default(),
            firewall: Firewall::default(),
            production_branch: "main".to_owned(),
            branch_previews_enabled: true,
            auto_deploy: true,
            worker_only: false,
            uptime_alerts_enabled: true,
            uptime_recovery_alerts: true,
            downtime_alert_delay_seconds: None,
            pause_alerts_during_deploy: None,
            imported_from: None,
            build: Default::default(),
            created_at: self.clock.now(),
        };
        if block_on(self.projects.by_id(&project.id)).unwrap().is_none() {
            block_on(self.projects.create(project)).unwrap();
        }
        let placement = Placement {
            project: ProjectId::parse(name).unwrap(),
            environment,
            server: server(on),
            memory_mb: 512,
            placed_at: self.clock.now(),
        };
        block_on(self.servers.place(placement)).unwrap();
    }

    /// `seconds` pass, and every server named in `calling` calls in again.
    fn later(&self, seconds: u64, calling: &[(&str, Option<&str>)]) {
        self.clock.advance(Duration::from_secs(seconds));
        for (id, address) in calling {
            self.calls(id, *address);
        }
    }

    fn placed(&self) -> Vec<String> {
        let placements = block_on(self.servers.placements()).unwrap();
        placements.iter().map(|p| format!("{} {} on {}", p.project, p.environment, p.server)).collect()
    }

    fn told(&self) -> Vec<String> {
        let recent = block_on(self.activity.recent(&self.team, 20)).unwrap();
        recent.iter().rev().map(|a| format!("{}: {} ({})", a.by, a.what, a.why)).collect()
    }
}

/// What `server`'s team is told once a failover's move took, its agent quiet `quiet` seconds, its router not reached
/// for `why`: an alert, written after what became of its apps.
fn offline_entry(server: &str, quiet: u64, why: &str) -> String {
    format!(
        "weft: {server} went offline and its router was not reached: any apps it ran were started again on the team's \
         other servers (its agent has not called for {quiet} s; {why})"
    )
}

/// srv_a reached at 203.0.113.1 running shop's production and previews, srv_b at 198.51.100.2 with room.
fn two_servers() -> World {
    let world = World::new();
    world.calls("srv_a", Some("203.0.113.1"));
    world.calls("srv_b", Some("198.51.100.2"));
    world.runs("shop", EnvTarget::Production, "srv_a");
    world.runs("shop", EnvTarget::Preview, "srv_a");
    world
}

#[test]
fn starts_a_failed_servers_apps_on_the_teams_other_servers_once() {
    let world = two_servers();
    world.later(31, &[("srv_b", Some("198.51.100.2"))]);
    let passed = world.pass();
    assert_eq!(passed.len(), 1);
    assert_eq!((passed[0].server.as_str(), passed[0].moved.len(), passed[0].stayed.len()), ("srv_a", 2, 0));
    assert_eq!(world.placed(), ["shop preview on srv_b", "shop production on srv_b"]);
    assert_eq!(*world.routers.asked.lock().unwrap(), ["http://203.0.113.1/"]);
    assert_eq!(
        world.told(),
        [
            "weft: started shop's production again on srv_b: srv_a stopped answering (its agent has not called for 31 s \
             and its router was not reached: connection timed out)"
                .to_owned(),
            "weft: started shop's previews again on srv_b: srv_a stopped answering (its agent has not called for 31 s \
             and its router was not reached: connection timed out)"
                .to_owned(),
            offline_entry("srv_a", 31, "connection timed out"),
        ]
    );
    let told = passed[0].told.as_ref().map(|t| format!("{}: {} ({})", t.by, t.what, t.why));
    assert_eq!(told, Some(offline_entry("srv_a", 31, "connection timed out")), "the pass says what it told");
    world.later(10, &[("srv_b", Some("198.51.100.2"))]);
    assert!(world.pass().is_empty(), "srv_a holds nothing now, so it is not asked again");
    assert_eq!(world.routers.asked.lock().unwrap().len(), 1);
    assert_eq!(world.told().len(), 3);
}

#[test]
fn leaves_a_server_whose_agent_still_calls() {
    let world = two_servers();
    world.later(29, &[("srv_b", Some("198.51.100.2"))]);
    assert!(world.pass().is_empty());
    assert!(world.routers.asked.lock().unwrap().is_empty(), "no router is asked of a server still calling");
    assert_eq!(world.placed(), ["shop preview on srv_a", "shop production on srv_a"]);
}

#[test]
fn leaves_a_server_that_is_only_cut_off_where_its_router_still_answers() {
    let world = two_servers();
    world.routers.answering.lock().unwrap().insert("http://203.0.113.1/".to_owned());
    world.later(600, &[("srv_b", Some("198.51.100.2"))]);
    assert!(world.pass().is_empty());
    assert_eq!(world.placed(), ["shop preview on srv_a", "shop production on srv_a"]);
    assert!(world.told().is_empty());
}

#[test]
fn asks_a_router_at_its_ipv6_address_in_brackets() {
    let world = World::new();
    world.calls("srv_a", Some("2001:db8::1"));
    world.calls("srv_b", None);
    world.runs("shop", EnvTarget::Production, "srv_a");
    world.routers.answering.lock().unwrap().insert("http://[2001:db8::1]/".to_owned());
    world.later(31, &[("srv_b", None)]);
    assert!(world.pass().is_empty());
    assert_eq!(*world.routers.asked.lock().unwrap(), ["http://[2001:db8::1]/"]);
}

#[test]
fn judges_a_server_that_never_said_where_it_is_reached_on_its_agent_alone() {
    let world = World::new();
    world.calls("srv_a", None);
    world.calls("srv_b", None);
    world.runs("shop", EnvTarget::Production, "srv_a");
    world.later(45, &[("srv_b", None)]);
    assert_eq!(world.pass()[0].moved.len(), 1);
    assert!(world.routers.asked.lock().unwrap().is_empty());
    assert_eq!(
        world.told(),
        [
            "weft: started shop's production again on srv_b: srv_a stopped answering (its agent has not called for 45 s, \
          and it never said where its router is reached)"
                .to_owned(),
            offline_entry("srv_a", 45, "it never said where its router is reached"),
        ]
    );
}

#[test]
fn fails_nothing_over_in_a_control_planes_first_minute() {
    let mut world = two_servers();
    world.later(31, &[("srv_b", Some("198.51.100.2"))]);
    world.started = world.clock.now().minus(Duration::from_secs(59));
    assert!(world.pass().is_empty());
    assert!(world.routers.asked.lock().unwrap().is_empty());
    world.started = world.clock.now().minus(Duration::from_secs(60));
    assert_eq!(world.pass()[0].moved.len(), 2);
}

#[test]
fn leaves_an_app_with_nowhere_to_go_waiting_and_says_nothing_of_it() {
    let world = World::new();
    world.calls("srv_a", Some("203.0.113.1"));
    world.runs("shop", EnvTarget::Production, "srv_a");
    world.later(31, &[]);
    let passed = world.pass();
    assert_eq!((passed[0].moved.len(), passed[0].stayed.len()), (0, 1));
    assert_eq!(passed[0].stayed[0].1, NoPlacement::AllOffline("prod".to_owned()));
    assert!(world.told().is_empty(), "a waiting app would be told every ten seconds");
    world.calls("srv_c", Some("198.51.100.3"));
    world.later(10, &[("srv_c", Some("198.51.100.3"))]);
    assert_eq!(world.pass()[0].moved, [(passed[0].stayed[0].0.clone(), server("srv_c"))]);
    assert_eq!(world.placed(), ["shop production on srv_c"]);
}

#[test]
fn starts_apps_only_on_the_same_teams_active_calling_servers() {
    let world = World::new();
    world.calls("srv_a", Some("203.0.113.1"));
    world.runs("shop", EnvTarget::Production, "srv_a");
    world.calls("srv_draining", None);
    block_on(world.servers.stand(&server("srv_draining"), Standing::Active, Standing::Draining, false))
        .unwrap();
    world.calls("srv_quiet", None);
    let other = AgentReport::new("0.1.0", Some(4096));
    let elsewhere = TeamId::parse("team_other").unwrap();
    world.later(31, &[("srv_draining", None)]);
    block_on(world.servers.seen(&server("srv_theirs"), &elsewhere, &other, world.clock.now())).unwrap();
    let passed = world.pass();
    let quiet: Vec<&str> = passed.iter().map(|f| f.server.as_str()).collect();
    assert_eq!(quiet, ["srv_a"], "srv_quiet holds nothing, so it is not judged");
    assert_eq!(passed[0].stayed.len(), 1);
    assert_eq!(world.placed(), ["shop production on srv_a"]);
}

#[test]
fn cancels_a_move_booked_off_a_failed_server_and_starts_the_app_at_once() {
    let world = two_servers();
    let ids = SequentialIds::default();
    let moving = Moving {
        team: &world.team,
        servers: &world.servers,
        projects: &world.projects,
        activity: &world.activity,
        domains: &world.domains,
        published: false,
        ids: &ids,
        clock: &world.clock,
    };
    block_on(moving.drain("srv_a", "octocat")).unwrap();
    world.later(31, &[("srv_b", Some("198.51.100.2"))]);
    assert_eq!(world.pass()[0].moved.len(), 2);
    let moves = block_on(world.servers.moving()).unwrap();
    assert!(moves.iter().all(|m| m.phase == MovePhase::Cancelled), "{moves:?}");
    let told = world.told();
    assert_eq!(told.len(), 5, "two moves stopped, two apps started and srv_a offline: {told:?}");
    assert_eq!(
        told[1],
        "weft: stopped moving shop's previews from srv_a to srv_b (srv_a failed: its agent has not called for 31 s \
         and its router was not reached: connection timed out)"
    );
    assert_eq!(world.placed(), ["shop preview on srv_b", "shop production on srv_b"]);
}

#[test]
fn cancels_a_move_booked_onto_a_failed_server_and_leaves_its_drain_going() {
    let world = World::new();
    world.calls("srv_a", Some("203.0.113.1"));
    world.calls("srv_b", Some("198.51.100.2"));
    world.runs("shop", EnvTarget::Production, "srv_a");
    let ids = SequentialIds::default();
    let moving = Moving {
        team: &world.team,
        servers: &world.servers,
        projects: &world.projects,
        activity: &world.activity,
        domains: &world.domains,
        published: false,
        ids: &ids,
        clock: &world.clock,
    };
    block_on(moving.drain("srv_a", "octocat")).unwrap();
    world.later(31, &[("srv_a", Some("203.0.113.1"))]);
    let passed = world.pass();
    assert_eq!((passed[0].server.as_str(), passed[0].moved.len()), ("srv_b", 0));
    let moves = block_on(world.servers.moving()).unwrap();
    assert!(moves.iter().all(|m| m.phase == MovePhase::Cancelled), "{moves:?}");
    let records = block_on(world.servers.list(&world.team)).unwrap();
    let a = records.iter().find(|r| r.id.as_str() == "srv_a").unwrap();
    assert_eq!(a.standing, Standing::Draining, "srv_a's drain goes on, to another server once one has room");
    assert_eq!(world.placed(), ["shop production on srv_a"]);
}

#[test]
fn tells_which_record_to_point_for_a_production_a_custom_domain_reaches_by_address() {
    let world = two_servers();
    let shop = ProjectId::parse("shop").unwrap();
    block_on(world.domains.add(&shop, &CustomDomain::parse("shop.example", &[]).unwrap())).unwrap();
    world.later(31, &[("srv_b", Some("198.51.100.2"))]);
    world.pass();
    let told = world.told();
    assert!(
        told[0].ends_with(
            "its router was not reached: connection timed out; point shop.example's A record at srv_b's address, \
             198.51.100.2)"
        ),
        "{told:?}"
    );
    assert!(!told[1].contains("shop.example"), "previews are not reached by the domain: {told:?}");
}

#[path = "failover_caught_tests.rs"]
mod caught;

#[path = "failover_spreads_tests.rs"]
mod spreads;

#[path = "failover_told_tests.rs"]
mod told;

#[path = "failover_together_tests.rs"]
mod together;
