//! Moves and spreads of an app its team stopped (`specs/tla/UnroutedMoves.tla`): no routing table names it, so the loop
//! takes them on itself, and leaves them to the agents once it is started.

use weft_domain::{Spread, SpreadEvent, SpreadPhase, failover};

use super::*;

impl Apps {
    /// Its team stops `name`, as one that was made stopped: no port writes a stop yet (#1832).
    fn stop(&self, name: &str) {
        let (team, projects) = (&self.world.team, &self.world.projects);
        let project = projects.forget_project(team, &ProjectSlug::parse(name).unwrap()).unwrap();
        let stopped = weft_testkit::stopped_project().stopped;
        block_on(projects.create(Project { stopped, ..project })).unwrap();
    }

    fn start(&self, name: &str) {
        assert!(block_on(self.world.projects.start(&ProjectId::parse(name).unwrap())).unwrap());
    }

    /// What a look finds stopped.
    pub(super) fn stopped(&self) -> BTreeSet<ProjectId> {
        let projects = block_on(self.world.projects.list(&self.world.team)).unwrap();
        projects.into_iter().filter(|p| p.stopped.is_some()).map(|p| p.id).collect()
    }

    /// One turn of the loop, `stopped` being the projects that the look found stopped.
    pub(super) fn turn_after(&self, stopped: &BTreeSet<ProjectId>) -> bool {
        let carried = block_on(self.carry(&self.world.bucket, stopped)).unwrap();
        self.world.step() || carried
    }

    pub(super) async fn carry(
        &self,
        bucket: &InBucket,
        stopped: &BTreeSet<ProjectId>,
    ) -> Result<bool, MoveError> {
        let unrouted = Unrouted { deployments: &self.world.deployments, abuse: &self.abuse, bucket, stopped };
        self.world.moving().carry_unrouted(unrouted).await
    }

    fn placement(&self, name: &str) -> Placement {
        let placements = block_on(self.world.servers.placements()).unwrap();
        placements.into_iter().find(|p| p.project.as_str() == name).unwrap()
    }
}

/// `must-fail-stopped` of `specs/tla/UnroutedMoves.tla`: left to the agents, it waited out its deadline.
#[test]
fn a_drain_takes_an_app_its_team_stopped_and_goes_on_with_the_next() {
    let apps = live();
    apps.stop("docs");
    let before = apps.placement("docs");
    moves_docs_then_shop(&apps, "it is stopped");
    let after = apps.placement("docs");
    assert_ne!(after.server, before.server);
    assert_eq!(after.memory_mb, before.memory_mb, "its memory is set aside where it is now");
}

#[test]
fn an_app_both_stopped_and_taken_down_is_said_to_be_taken_down() {
    let apps = live();
    apps.stop("docs");
    apps.take_down("docs");
    moves_docs_then_shop(&apps, "it is taken down");
}

#[test]
fn an_app_stopped_after_the_switch_ends_its_move_and_frees_both_servers() {
    let apps = live();
    let docs = apps.world.drain("srv_1").unwrap().moving.unwrap();
    let to = docs.to.to_string();
    apps.world.report(&to, &docs.id, MoveStep::Staged);
    apps.world.report("srv_1", &docs.id, MoveStep::Stopped);
    assert!(apps.busy("srv_1") && apps.busy(&to));
    apps.stop("docs");
    assert!(block_on(apps.carry(&InBucket::NoBucket, &apps.stopped())).unwrap());
    assert_eq!((apps.world.phase(&docs.id), apps.world.where_is("docs")), (MovePhase::Done, to.clone()));
    assert!(!apps.busy("srv_1") && !apps.busy(&to));
}

#[test]
fn a_stopped_app_whose_only_build_is_on_its_server_stays_there() {
    let apps = live();
    let docs = apps.world.drain("srv_1").unwrap().moving.unwrap();
    apps.deployed("docs", None, Some(BuildEnd::Ready));
    apps.stop("docs");
    let before = apps.placement("docs");
    assert!(apps.turn());
    assert_eq!((apps.world.phase(&docs.id), apps.placement("docs")), (MovePhase::Cancelled, before));
    assert_eq!(apps.world.standing("srv_1"), Standing::Active);
    let said = apps.world.log().last().unwrap().clone();
    let why =
        "(it is stopped, and only srv_1 has the build of the folder it came from; srv_1 takes apps again)";
    assert!(said.ends_with(why), "{said}");
}

/// The deploy that is to start it may be the one that builds.
#[test]
fn a_build_of_a_stopped_app_is_waited_for() {
    let apps = live();
    let docs = apps.world.drain("srv_1").unwrap().moving.unwrap();
    apps.deployed("docs", Some("c"), None);
    apps.stop("docs");
    assert!(!apps.turn());
    assert_eq!(apps.world.phase(&docs.id), docs.phase);
}

/// The look found it stopped, and its own turn asks again (`must-fail-again` of `specs/tla/UnroutedMoves.tla`). From
/// there its agents take each step, as they do for any app they see.
#[test]
fn an_app_started_between_the_look_and_its_turn_is_carried_on_by_the_agents() {
    let apps = live();
    let docs = apps.world.drain("srv_1").unwrap().moving.unwrap();
    let to = docs.to.to_string();
    apps.world.report(&to, &docs.id, MoveStep::Staged);
    apps.stop("docs");
    let looked = apps.stopped();
    apps.start("docs");
    assert!(!apps.turn_after(&looked));
    assert_eq!(
        (apps.world.phase(&docs.id), apps.world.where_is("docs")),
        (MovePhase::Staged, "srv_1".to_owned())
    );
    assert!(apps.world.report("srv_1", &docs.id, MoveStep::Stopped));
    assert!(apps.world.report(&to, &docs.id, MoveStep::Running));
    assert_eq!((apps.world.phase(&docs.id), apps.world.where_is("docs")), (MovePhase::Started, to));
}

/// `shop`'s production spreads to srv_2, still starting or serving there.
#[test]
fn the_spreads_of_a_stopped_production_end() {
    let ends = |apps: &Apps| block_on(apps.world.moving().end_unrouted_spreads(&apps.abuse)).unwrap();
    for (serves, left) in [(false, vec![]), (true, vec![SpreadPhase::Leaving])] {
        let apps = live();
        let (servers, now) = (&apps.world.servers, apps.world.clock.now());
        let (shop, on) = (ProjectId::parse("shop").unwrap(), server("srv_2"));
        let made = Spread {
            team: apps.world.team.clone(),
            project: shop.clone(),
            server: on.clone(),
            memory_mb: 512,
            phase: SpreadPhase::Starting,
            made_at: now,
            left_at: None,
        };
        assert!(block_on(servers.spread(made, failover::cutoff(now))).unwrap());
        if serves {
            assert!(block_on(servers.advance_spread(&shop, &on, SpreadEvent::Serve)).unwrap());
        }
        assert!(!ends(&apps), "it runs");
        apps.stop("shop");
        assert!(ends(&apps));
        let phases = || -> Vec<SpreadPhase> {
            block_on(servers.spreads()).unwrap().into_iter().map(|spread| spread.phase).collect()
        };
        assert_eq!(phases(), left);
        assert!(!ends(&apps), "once");
    }
}
