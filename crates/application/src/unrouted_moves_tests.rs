//! Moves of apps no agent sees (`specs/tla/UnroutedMoves.tla`), and of one its target never runs.

use std::time::Duration;

use weft_adapter_fakes::{MemoryAbuse, MemoryDeployments};
use weft_domain::BuildEnd;
use weft_domain::abuse::{Takedown, TakenDownBy};
use weft_domain::moves::busy;
use weft_ports::AbuseStore;

use super::*;
use crate::deployments::Deployments;
use crate::unrouted_moves::Unrouted;

struct Apps {
    world: World,
    abuse: MemoryAbuse,
}

fn nothing_deployed() -> Apps {
    Apps { world: pool(), abuse: MemoryAbuse::default() }
}

/// `pool()`: srv_1 runs `docs` and `shop`, both live, `docs` from a commit.
fn live() -> Apps {
    let apps = nothing_deployed();
    apps.deployed("docs", Some("a"), Some(BuildEnd::Ready));
    apps.deployed("shop", Some("b"), Some(BuildEnd::Ready));
    apps
}

/// The same, but `docs`'s first deployment ended as `end`, or is still building.
fn first_deploy(end: Option<BuildEnd>) -> Apps {
    let apps = nothing_deployed();
    apps.deployed("docs", Some("a"), end);
    apps.deployed("shop", Some("b"), Some(BuildEnd::Ready));
    apps
}

impl Apps {
    fn of(&self) -> Deployments<'_, MemoryDeployments, SequentialIds, ManualClock> {
        Deployments { store: &self.world.deployments, ids: &self.world.ids, clock: &self.world.clock }
    }

    /// A deployment of `name`'s main branch, from the commit `from` or a folder, its build ended as `end`.
    fn deployed(&self, name: &str, from: Option<&str>, end: Option<BuildEnd>) {
        let projects = block_on(self.world.projects.list(&self.world.team)).unwrap();
        let project = projects.iter().find(|p| p.id.as_str() == name).unwrap();
        let commit = from.map(|digit| digit.repeat(40));
        let started = block_on(self.of().start(project, "main", commit)).unwrap();
        if let Some(end) = end {
            block_on(self.of().finish(&project.id, &started.id, end, Vec::new(), None, None)).unwrap();
        }
    }

    fn take_down(&self, name: &str) {
        let project = ProjectId::parse(name).unwrap();
        let (by, at) = (TakenDownBy::Operator, self.world.clock.now());
        block_on(self.abuse.take_down(&Takedown { project, by, reason: "phishing".to_owned(), at })).unwrap();
    }

    /// One turn of the loop, as the control plane takes it.
    fn turn(&self) -> bool {
        let unrouted =
            Unrouted { deployments: &self.world.deployments, abuse: &self.abuse, bucket: self.world.bucket };
        let carried = block_on(self.world.moving().carry_unrouted(unrouted)).unwrap();
        self.world.step() || carried
    }

    fn busy(&self, id: &str) -> bool {
        busy(&server(id), &block_on(self.world.servers.moving()).unwrap())
    }
}

/// A drain of srv_1 began with `docs`, which no agent sees: it goes, and `shop`'s move is booked in the same turn.
fn moves_docs_then_shop(apps: &Apps, why: &str) {
    let world = &apps.world;
    let docs = world.drain("srv_1").unwrap().moving.unwrap();
    assert_eq!((docs.project.as_str(), world.where_is("docs").as_str()), ("docs", "srv_1"));
    assert!(apps.turn());
    assert_eq!((world.phase(&docs.id), world.where_is("docs")), (MovePhase::Done, docs.to.to_string()));
    let said =
        format!("drain: moved docs's production from srv_1 to {} (nothing of it runs: {why})", docs.to);
    assert!(world.log().contains(&said), "{:?}", world.log());
    let next = block_on(world.servers.moving()).unwrap();
    assert_eq!(
        next.iter().map(|m| (m.project.as_str(), m.phase)).collect::<Vec<_>>(),
        [("shop", MovePhase::Booked)]
    );
    apps.turn();
    assert_eq!(world.phase(&next[0].id), MovePhase::Booked, "shop is live: its agents take it from here");
}

#[test]
fn a_drain_takes_an_app_whose_first_build_failed_and_goes_on_with_the_next() {
    let apps = first_deploy(Some(BuildEnd::Failed("npm ci exited with 1".to_owned())));
    moves_docs_then_shop(&apps, "it has no deployment that worked");
}

#[test]
fn a_drain_takes_an_app_the_operator_took_down() {
    let apps = live();
    apps.take_down("docs");
    moves_docs_then_shop(&apps, "it is taken down");
}

#[test]
fn a_first_build_under_way_is_waited_for() {
    let apps = first_deploy(None);
    let docs = apps.world.drain("srv_1").unwrap().moving.unwrap();
    apps.turn();
    assert_eq!(apps.world.phase(&docs.id), MovePhase::Booked, "it may work, and be on srv_1");
}

#[test]
fn an_app_taken_down_after_the_switch_ends_its_move_and_frees_both_servers() {
    let apps = live();
    let docs = apps.world.drain("srv_1").unwrap().moving.unwrap();
    let to = docs.to.to_string();
    apps.world.report(&to, &docs.id, MoveStep::Staged);
    apps.world.report("srv_1", &docs.id, MoveStep::Stopped);
    assert!(apps.busy("srv_1") && apps.busy(&to));
    apps.take_down("docs");
    let unrouted = Unrouted { deployments: &apps.world.deployments, abuse: &apps.abuse, bucket: Some(false) };
    assert!(block_on(apps.world.moving().carry_unrouted(unrouted)).unwrap());
    assert_eq!((apps.world.phase(&docs.id), apps.world.where_is("docs")), (MovePhase::Done, to.clone()));
    assert!(!apps.busy("srv_1") && !apps.busy(&to));
}

/// Put back, a folder's deployment has nothing to be built from but what srv_1 has.
#[test]
fn an_app_taken_down_whose_only_build_is_on_its_server_stays_there_unless_a_bucket_keeps_it() {
    for bucket in [false, true] {
        let mut apps = live();
        apps.world.bucket = Some(bucket);
        let docs = apps.world.drain("srv_1").unwrap().moving.unwrap();
        apps.deployed("docs", None, Some(BuildEnd::Ready));
        apps.take_down("docs");
        assert!(apps.turn());
        if bucket {
            assert_eq!(apps.world.where_is("docs"), docs.to.to_string());
            continue;
        }
        assert_eq!(
            (apps.world.phase(&docs.id), apps.world.where_is("docs")),
            (MovePhase::Cancelled, "srv_1".to_owned())
        );
        assert_eq!(
            apps.world.standing("srv_1"),
            Standing::Active,
            "as an app that fits nowhere stops a drain"
        );
        let said = apps.world.log().last().unwrap().clone();
        assert!(said.contains("only srv_1 has the build of the folder it came from"), "{said}");
    }
}

/// Cancelled, its move would stop the drain, and say that srv_1 alone has a build the bucket may keep.
#[test]
fn an_app_taken_down_waits_while_the_bucket_connection_cannot_be_read() {
    let mut apps = live();
    let docs = apps.world.drain("srv_1").unwrap().moving.unwrap();
    apps.deployed("docs", None, Some(BuildEnd::Ready));
    apps.take_down("docs");
    let said = apps.world.log();
    apps.world.bucket = None;
    assert!(!apps.turn());
    assert_eq!((apps.world.phase(&docs.id), apps.world.standing("srv_1")), (docs.phase, Standing::Draining));
    assert_eq!(apps.world.log(), said);
    apps.world.bucket = Some(true);
    assert!(apps.turn());
    assert_eq!(apps.world.where_is("docs"), docs.to.to_string());
}

#[test]
fn a_move_whose_target_never_runs_the_app_goes_on_after_a_quarter_of_an_hour() {
    let apps = live();
    let docs = apps.world.drain("srv_1").unwrap().moving.unwrap();
    let to = docs.to.to_string();
    apps.world.report(&to, &docs.id, MoveStep::Staged);
    apps.world.report("srv_1", &docs.id, MoveStep::Stopped);
    let calls_in = || {
        for id in ["srv_1", "srv_2", "srv_3"] {
            apps.world.connected(id, 4096);
        }
    };
    apps.world.clock.advance(Duration::from_secs(14 * 60));
    calls_in();
    apps.turn();
    assert_eq!(apps.world.phase(&docs.id), MovePhase::Switched, "it may be slow to start");
    apps.world.clock.advance(Duration::from_secs(60));
    calls_in();
    assert!(apps.turn());
    assert_eq!(apps.world.phase(&docs.id), MovePhase::Started);
    assert!(!apps.busy(&to), "it takes other moves");
    let said = apps.world.log();
    let line = format!(
        "drain: docs's production moved to {to}, where it has not started (15 minutes since it left srv_1; its logs say why)"
    );
    assert!(said.contains(&line), "{said:?}");
}

#[path = "only_builds_tests.rs"]
mod only_builds;
