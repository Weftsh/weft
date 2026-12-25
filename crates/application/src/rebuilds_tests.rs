//! The builds a server names together (`Builds::rebuild_named`): each is judged alone, by where its own app is
//! (`specs/tla/Placement.tla`). The tests beside `builds_tests.rs` hold `rebuild`, which asks for one, to the rest.

use std::time::Duration;

use weft_adapter_fakes::{ManualClock, MemoryDeployments, MemoryJobs, MemoryServers, SequentialIds};
use weft_domain::{AgentReport, JobState, MoveCause, MoveId, MovePhase, Removed, SpreadPhase, Timestamp};
use weft_testkit::{block_on, deployment_store::revision, project_store::project};

use super::*;
use crate::builds::BuildPolicy;
use crate::free_gate::Unbilled;

const AT: Timestamp = Timestamp::from_millis(0);

struct World {
    jobs: MemoryJobs,
    deployments: MemoryDeployments,
    servers: MemoryServers,
    ids: SequentialIds,
    clock: ManualClock,
}

impl World {
    /// With the servers `on`, of the team whose the apps are.
    fn with(on: &[&str]) -> Self {
        let (jobs, deployments, servers) = Default::default();
        let world =
            Self { jobs, deployments, servers, ids: SequentialIds::default(), clock: ManualClock::at(0) };
        for id in on {
            let report = AgentReport::new("0.1.0", Some(8192));
            block_on(world.servers.seen(&server(id), &team(), &report, Timestamp::from_millis(1))).unwrap();
        }
        world
    }

    /// The project `prj_<name>` with its production, `rev_<name>`, ready, made otherwise by `but`, and placed `on`.
    fn app(&self, name: &str, on: Option<&str>, but: impl FnOnce(&mut Revision)) -> Project {
        let its = project(&format!("prj_{name}"), team().as_str(), name);
        let mut made = revision(&format!("rev_{name}"), its.id.as_str(), RevisionStatus::Ready, 1);
        but(&mut made);
        if let Some(on) = on {
            let (project, environment) = (its.id.clone(), made.environment);
            let at = Placement { project, environment, server: server(on), memory_mb: 512, placed_at: AT };
            assert!(block_on(self.servers.place(at)).unwrap().is_some());
        }
        block_on(self.deployments.add_revision(made)).unwrap();
        its
    }

    /// The deployments queued for `on`, which names those of `names`, of `ours`, in the data folder `folder`.
    fn queued(&self, ours: &[Project], names: &[&str], on: &str, folder: &str, kept: bool) -> Vec<String> {
        let jobs = self.jobs_for(ours, names, on, folder, kept);
        jobs.iter().map(|job| job.kind.revision().as_str().trim_start_matches("rev_").to_owned()).collect()
    }

    /// The jobs that stand for them.
    fn jobs_for(&self, ours: &[Project], names: &[&str], on: &str, folder: &str, kept: bool) -> Vec<Job> {
        let builds = Builds {
            jobs: &self.jobs,
            deployments: &self.deployments,
            servers: &self.servers,
            ids: &self.ids,
            clock: &self.clock,
            policy: BuildPolicy { lease: Duration::from_secs(30), max_attempts: 2, max_renewals: 10 },
            gate: Unbilled,
        };
        let id = |name: &str| ProjectId::parse(&format!("prj_{name}")).unwrap();
        let named: Vec<_> =
            names.iter().map(|name| (id(name), RevisionId::parse(&format!("rev_{name}")).unwrap())).collect();
        let jobs = block_on(builds.rebuild_named(ours, &named, &server(on), folder, kept)).unwrap();
        assert!(jobs.iter().all(|job| job.kind.only_for() == Some(&server(on))), "{jobs:?}");
        jobs
    }
}

fn team() -> TeamId {
    TeamId::first()
}

fn server(id: &str) -> ServerId {
    ServerId::parse(id).unwrap()
}

#[test]
fn leaves_out_each_build_that_may_not_be_made_there_and_queues_the_others() {
    let world = World::with(&["s1", "s2"]);
    let on = Some("s1");
    let ours = [
        world.app("zoo", on, |_| ()),
        world.app("building", on, |made| made.status = RevisionStatus::Building),
        world.app("elsewhere", Some("s2"), |_| ()),
        world.app("removed", on, |made| {
            (made.environment, made.branch) = (EnvTarget::Preview, "feature".to_owned());
            made.removed = Some(Removed { at: AT, by: "ana".to_owned() });
        }),
        world.app("folder", on, |made| made.commit = None),
        project("prj_unknown", team().as_str(), "unknown"),
        world.app("api", on, |_| ()),
    ];
    // Placed on s1 too, and no project of the team's.
    world.app("theirs", on, |_| ());
    let names = ["zoo", "building", "elsewhere", "removed", "folder", "unknown", "theirs", "api", "zoo"];
    assert_eq!(world.queued(&ours, &names, "s1", "f1", false), ["zoo", "api"], "in the order named");
    assert_eq!(world.queued(&ours, &names, "s1", "f1", true), ["zoo", "folder", "api"], "from the bucket");
    assert_eq!(world.queued(&ours, &names, "s1", "../../etc", true), [""; 0], "no plain name");
}

#[test]
fn a_move_or_a_spread_of_one_app_lets_a_server_build_no_other() {
    let world = World::with(&["s1", "s2"]);
    let ours = ["moving", "spread", "staying"].map(|name| world.app(name, Some("s1"), |_| ()));
    let [moving, spread, _] = ours.each_ref().map(|project| project.id.clone());
    let leaves = Move {
        id: MoveId::parse("mov_1").unwrap(),
        team: team(),
        project: moving,
        environment: EnvTarget::Production,
        from: server("s1"),
        to: server("s2"),
        memory_mb: 512,
        phase: MovePhase::Booked,
        cause: MoveCause::Drain,
        booked_at: AT,
        changed_at: AT,
        names_at: None,
        led_at: None,
        why: None,
    };
    let (server, phase) = (server("s2"), SpreadPhase::Starting);
    let to =
        Spread { team: team(), project: spread, server, memory_mb: 512, phase, made_at: AT, left_at: None };
    assert!(block_on(world.servers.spread(to, AT)).unwrap());
    assert!(block_on(world.servers.book(leaves)).unwrap());
    let names = ["staying", "spread", "moving"];
    assert_eq!(world.queued(&ours, &names, "s2", "f1", false), ["spread", "moving"]);
    assert_eq!(world.queued(&ours, &names, "s1", "f1", false), names, "where each is placed");
}

#[test]
fn places_a_production_that_is_placed_nowhere_and_builds_it_and_the_others_there() {
    let world = World::with(&["s1"]);
    let ours = [("api", Some("s1")), ("nowhere", None), ("zoo", Some("s1"))];
    let ours = ours.map(|(name, on)| world.app(name, on, |_| ()));
    let names = ["api", "nowhere", "zoo"];
    assert_eq!(world.queued(&ours, &names, "s1", "f1", false), names);
    let placed = block_on(world.servers.placements_of(&[ours[1].id.clone()])).unwrap();
    assert_eq!(placed.first().map(|p| &p.server), Some(&server("s1")));
}

fn ids(jobs: &[Job]) -> Vec<&str> {
    jobs.iter().map(|job| job.id.as_str()).collect()
}

/// `specs/tla/Rebuild.tla`: a folder's build is queued or running once at a time (`RebuildMC.must-fail-twice.cfg`), and
/// one that gave up is asked for again in the next round (`RebuildMC.must-fail-noretry.cfg`), also when it gave up just
/// after the queue was read, so that the claim itself found nothing to hand out.
#[test]
fn asks_again_for_a_build_that_ended_after_the_queue_was_read_and_takes_an_id_for_a_new_job_alone() {
    let world = World::with(&["s1"]);
    let ours = ["api", "blog", "zoo"].map(|name| world.app(name, Some("s1"), |_| ()));
    let asked = |names: &[&str]| world.jobs_for(&ours, names, "s1", "f1", false);
    assert_eq!(ids(&asked(&["zoo", "api"])), ["job_1", "job_2"]);

    world.clock.advance(Duration::from_secs(600));
    assert_eq!(
        ids(&asked(&["api", "blog", "zoo"])),
        ["job_2", "job_3", "job_1"],
        "queued a round ago, or new"
    );
    let (s1, projects) = (server("s1"), ours.each_ref().map(|project| project.id.clone()));
    let claim = |id: &'static str| {
        let its = move |job: &Job| job.id.as_str() == id;
        let lease = Duration::from_secs(30);
        block_on(world.jobs.claim(&s1, &projects, world.clock.now(), lease, &its)).unwrap()
    };
    let zoo = claim("job_1").unwrap();
    assert_eq!(ids(&asked(&["zoo"])), ["job_1"], "it runs as the queue is read");
    block_on(world.jobs.finish(&zoo.id, &s1, world.clock.now(), Err("unreachable".to_owned()))).unwrap();
    assert_eq!(claim("job_1"), None, "and ended before the claim looks");
    let again = asked(&["blog", "zoo", "api"]);
    assert_eq!(ids(&again), ["job_3", "job_4", "job_2"], "the next claim asks for it, and for it alone");
    assert_eq!(again[1].lease.state, JobState::Queued);
}
