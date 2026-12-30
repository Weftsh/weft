//! What the autoscaler does with an app that has its only build on the server it runs on: it was deployed from a folder,
//! and the team has no bucket (decision 0071). It moves and spreads none, removes no server that runs one, and goes on
//! with what it can do.

use weft_domain::autoscale::still_valid;
use weft_domain::{Pool, ServerLabel, SpreadPhase};
use weft_ports::SpreadStore;

use super::*;
use crate::pool::{Waiting, pool_of};
use crate::pool_load::{Minutes, add_loads};

const NO_BUCKET: Option<bool> = Some(false);
const BUCKET: Option<bool> = Some(true);
const UNREAD: Option<bool> = None;

const COMMIT: Option<&str> = Some("c0ffee");

/// What `bucket` answers of every build, where it holds each it was sent.
fn held_where(bucket: Option<bool>) -> InBucket {
    match bucket {
        Some(true) => InBucket::Held,
        Some(false) => InBucket::NoBucket,
        None => InBucket::Unknown,
    }
}

impl World {
    /// One look, `bucket` saying whether the team has one: what it wrote.
    fn looks(&self, bucket: Option<bool>) -> Option<String> {
        let kept = held_where(bucket);
        let autoscaling = Autoscaling { bucket, kept: &kept, ..self.autoscaling() };
        let mut looked = block_on(autoscaling.tick(|_| Some(&self.cloud), &test_release())).unwrap();
        assert!(looked.wrote.len() <= 1 && looked.failed.is_empty(), "{looked:?}");
        looked.wrote.pop().map(|entry| entry.what)
    }

    /// Three looks that do nothing leave nothing in the log.
    fn says_nothing_in_three_looks(&self, bucket: Option<bool>) {
        assert_eq!([self.looks(bucket), self.looks(bucket), self.looks(bucket)], [None, None, None]);
        assert_eq!(block_on(self.activity.recent(&self.team, 10)).unwrap(), []);
        assert!(block_on(self.servers.moving()).unwrap().is_empty());
        assert!(block_on(self.servers.spreads()).unwrap().is_empty());
    }

    fn takes_spreads(&self, server: &str) {
        let report =
            AgentReport { cpus: Some(2), takes_spreads: true, ..AgentReport::new("0.1.0", Some(4096)) };
        block_on(self.servers.seen(&id(server), &self.team, &report, self.clock.now())).unwrap();
    }
}

fn prj(name: &str) -> ProjectId {
    ProjectId::parse(&format!("prj_{name}")).unwrap()
}

/// srv_own runs shop, from a folder and the busiest, and blog, of `blog`, and is busy; srv_two is quiet, with room.
fn busy(blog: Option<&str>) -> World {
    let world = World::new(4096, "3", ScalingMode::On);
    world.clock.advance(Duration::from_secs(45));
    world.calls_in("srv_own", 2);
    world.serving("shop", "srv_own", None);
    world.serving("blog", "srv_own", blog);
    world.used(&prj("shop"), "srv_own", 60);
    world.used(&prj("blog"), "srv_own", 30);
    world.calls_in("srv_two", 2);
    world
}

#[test]
fn moves_the_next_app_off_a_busy_server_and_the_busiest_once_a_bucket_has_its_build() {
    for (bucket, app) in [(NO_BUCKET, "blog"), (UNREAD, "blog"), (BUCKET, "shop")] {
        let said = busy(COMMIT).looks(bucket);
        assert_eq!(said, Some(format!("moving {app}'s production from srv_own to srv_two")), "{bucket:?}");
    }
}

#[test]
fn a_server_none_of_whose_apps_may_move_is_not_busy_and_no_server_is_added_for_it() {
    for bucket in [NO_BUCKET, UNREAD] {
        let world = busy(None);
        // Were it busy, srv_two would not do either: one would be added.
        assert!(
            block_on(world.servers.stand(&id("srv_two"), Standing::Active, Standing::Draining, true))
                .unwrap()
        );
        world.says_nothing_in_three_looks(bucket);
        assert_eq!(world.machines(), 0);
        let added = world.looks(BUCKET).unwrap();
        assert!(added.starts_with("added srv_"), "with a bucket it is busy: {added}");
    }
}

/// A server Weft made that runs `name`, which sets the least aside of all.
fn made_with(world: &World, name: &str, commit: Option<&str>) -> ServerId {
    let made = world.made_and_called_in(4096).id;
    world.serving(name, made.as_str(), commit);
    made
}

#[test]
fn keeps_a_quiet_server_that_runs_an_app_from_a_folder_and_says_nothing_of_it() {
    for bucket in [NO_BUCKET, UNREAD] {
        let world = World::new(4096, "2", ScalingMode::On);
        let made = made_with(&world, "shop", None);
        world.says_nothing_in_three_looks(bucket);
        assert_eq!(world.standing(&made), Standing::Active);
        let drained = world.looks(BUCKET).unwrap();
        assert!(drained.starts_with(&format!("draining {made} to remove it")), "{drained}");
    }
}

#[test]
fn removes_another_quiet_server_than_the_one_that_runs_an_app_from_a_folder() {
    let world = World::new(8192, "3", ScalingMode::On);
    let made = made_with(&world, "shop", None);
    let other = made_with(&world, "blog", COMMIT);
    let last = made_with(&world, "docs", COMMIT);
    assert!(made < other && other < last, "they set as much aside, so the first by its id would go");
    let drained = world.looks(NO_BUCKET).unwrap();
    assert!(drained.starts_with(&format!("draining {other} to remove it")), "{drained}");
    assert_eq!(world.standing(&made), Standing::Active);
}

/// shop, from a folder, alone on srv_own and filling it, and srv_two quiet: both agents take spreads.
fn filling(cloud: bool) -> World {
    let world = World::new(4096, "2", ScalingMode::On);
    world.clock.advance(Duration::from_secs(45));
    world.takes_spreads("srv_own");
    world.takes_spreads("srv_two");
    world.serving("shop", "srv_own", None);
    world.used(&prj("shop"), "srv_own", 90);
    if !cloud {
        block_on(world.autoscaling().cloud().disconnect(CloudKind::Hetzner)).unwrap();
    }
    world
}

#[test]
fn spreads_no_production_from_a_folder_with_a_cloud_or_without_until_a_bucket_has_its_build() {
    for (cloud, bucket) in [(true, NO_BUCKET), (true, UNREAD), (false, NO_BUCKET), (false, UNREAD)] {
        let world = filling(cloud);
        world.says_nothing_in_three_looks(bucket);
        assert_eq!(world.machines(), 0, "nor is a server added for it");
        assert_eq!(
            world.looks(BUCKET).as_deref(),
            Some("spreading shop's production from srv_own to srv_two")
        );
    }
}

/// The busiest production that another server can get the build of spreads in its place.
#[test]
fn spreads_the_next_production_of_a_busy_server() {
    for (bucket, app) in [(NO_BUCKET, "blog"), (UNREAD, "blog"), (BUCKET, "shop")] {
        let world = busy(COMMIT);
        world.takes_spreads("srv_own");
        world.takes_spreads("srv_two");
        let said = world.looks(bucket);
        assert_eq!(said, Some(format!("spreading {app}'s production from srv_own to srv_two")), "{bucket:?}");
    }
}

/// shop was of a commit when the look began, and is deployed from a folder before what it decided is done.
#[test]
fn makes_no_spread_of_an_app_deployed_from_a_folder_since_it_was_decided() {
    let spread = || Scaling::Spread { from: id("srv_own"), to: id("srv_two"), project: prj("shop") };
    let shown = |world: &World| {
        let records = block_on(world.servers.list(&world.team)).unwrap();
        let whereabouts = block_on(world.autoscaling().moving().whereabouts()).unwrap();
        let (policy, now) = (ScalingPolicy::default(), world.clock.now());
        let mut pool = pool_of(2, &[], &records, &whereabouts, None, Waiting::default(), now);
        add_loads(&mut pool, &records, &whereabouts, &Minutes::default(), &policy, now);
        pool
    };
    for (bucket, made) in [(NO_BUCKET, false), (UNREAD, false), (BUCKET, true)] {
        let world = filling(true);
        let kept = held_where(bucket);
        let autoscaling = Autoscaling { bucket, kept: &kept, ..world.autoscaling() };
        let done = block_on(autoscaling.spread_act(&spread(), &shown(&world))).unwrap();
        assert_eq!(done.is_some(), made, "{bucket:?}");
        let spreads = block_on(world.servers.spreads()).unwrap();
        assert_eq!(spreads.iter().filter(|s| s.phase == SpreadPhase::Starting).count(), usize::from(made));
    }
}

/// What a look reads of deployments: with a bucket nothing, as before, and without one those of the team's own placed
/// projects, each in the same two reads for them all.
#[test]
fn reads_the_deployments_of_the_teams_placed_projects_alone_and_none_with_a_bucket() {
    let world = World::new(8192, "2", ScalingMode::On);
    world.serving("shop", "srv_own", COMMIT);
    world.serving("blog", "srv_own", COMMIT);
    world.waiting_build(&world.team, "prj_placed_nowhere");
    let theirs = TeamId::parse("team_b").unwrap();
    let report = AgentReport::new("0.1.0", Some(4096));
    block_on(world.servers.seen(&id("srv_theirs"), &theirs, &report, world.clock.now())).unwrap();
    let project = weft_testkit::project_store::project("prj_theirs", theirs.as_str(), "theirs");
    block_on(world.projects.create(project)).unwrap();
    let placement = Placement {
        project: prj("theirs"),
        environment: EnvTarget::Production,
        server: id("srv_theirs"),
        memory_mb: 512,
        placed_at: world.clock.now(),
    };
    block_on(world.servers.place(placement)).unwrap();
    let read = |bucket| {
        let before = world.deployments.times_read();
        assert_eq!(world.looks(bucket), None);
        world.deployments.times_read() - before
    };
    // The store in memory reads each project in turn, for `routed` and for `standing`.
    assert_eq!([read(BUCKET), read(NO_BUCKET), read(UNREAD)], [0, 4, 4]);
}

/// An app from a folder in a team whose bucket lets it move evens servers out as any other does (decision 0246).
#[test]
fn evens_servers_out_with_an_app_from_a_folder_once_a_bucket_has_its_build() {
    for (bucket, app) in [(NO_BUCKET, "docs"), (UNREAD, "docs"), (BUCKET, "blog")] {
        let world = World::new(1024, "2", ScalingMode::On);
        world.calling("srv_own", 1024);
        world.serving("blog", "srv_own", None);
        world.serving("docs", "srv_own", COMMIT);
        world.calling("srv_z", 4096);
        let said = world.looks(bucket);
        assert_eq!(said, Some(format!("moving {app}'s production from srv_own to srv_z")), "{bucket:?}");
    }
}

const SPEC: &str = include_str!("../../../specs/tla/Autoscaler.tla");

/// The re-check as the model has it, word for word: `Model::drains` and `Model::relieves` are these lines in Rust.
const RULE: [&str; 8] = [
    "CASE d.kind = \"drain\" -> \\A a \\in only : where[a] # d.target",
    "[] d.kind \\in {\"relieve\", \"even\"} -> d.app \\notin only",
    "[] d.kind = \"drain\" -> srv[d.target] = \"active\" /\\ Cardinality(Active) > 1",
    "/\\ srv[d.target] = \"active\" /\\ where[d.app] = d.target",
    "/\\ srv[d.to] = \"active\" /\\ d.to # d.target",
    "ValidButServices(d) == ValidButThree(d) /\\ TakesItsKind(d) /\\ LeavesOnlyBuilds(d)",
    "LeavesServices(d) == d.kind \\in {\"drain\", \"destroy\"} => d.target \\notin services",
    "Valid(d) == ValidButServices(d) /\\ LeavesServices(d)",
];

const SERVERS: [&str; 3] = ["srv_1", "srv_2", "srv_own"];
const APPS: [&str; 2] = ["a1", "a2"];

/// A state of the model with no move booked, by the places of its servers and apps in the lists above.
#[derive(Debug, Clone, Copy)]
struct Model {
    active: [bool; 3],
    takes: [bool; 3],
    place: [usize; 2],
    only: [bool; 2],
}

impl Model {
    fn all() -> impl Iterator<Item = Self> {
        (0..2_usize.pow(8) * 9).map(|n| {
            let bit = |i: u32| n / 9 / 2_usize.pow(i) % 2 == 1;
            Self {
                active: [bit(0), bit(1), bit(2)],
                takes: [bit(3), bit(4), bit(5)],
                place: [n % 3, n / 3 % 3],
                only: [bit(6), bit(7)],
            }
        })
    }

    fn drains(&self, s: usize) -> bool {
        let active = self.active.iter().filter(|a| **a).count();
        self.active[s] && active > 1 && (0..2).all(|a| !self.only[a] || self.place[a] != s)
    }

    fn relieves(&self, a: usize, s: usize, t: usize) -> bool {
        let stands = self.active[s] && self.place[a] == s && self.active[t] && t != s;
        stands && self.takes[t] && !self.only[a]
    }

    /// The pool as a look reads it, each server with room for both.
    fn pool(&self) -> Pool {
        let world = World::new(4096, "3", ScalingMode::On);
        for (s, server) in SERVERS.iter().enumerate() {
            world.calling(server, 4096);
            let labels = ServerLabel::parse_set(if self.takes[s] { "prod" } else { "build" }).unwrap();
            assert!(block_on(world.servers.label(&world.team, &id(server), labels)).unwrap());
        }
        for (a, app) in APPS.iter().enumerate() {
            world.serving(app, SERVERS[self.place[a]], COMMIT.filter(|_| !self.only[a]));
        }
        for (server, _) in SERVERS.iter().zip(self.active).filter(|(_, active)| !active) {
            block_on(world.servers.stand(&id(server), Standing::Active, Standing::Draining, false)).unwrap();
        }
        let records = block_on(world.servers.list(&world.team)).unwrap();
        let projects = block_on(world.projects.list(&world.team)).unwrap();
        let whereabouts = block_on(world.autoscaling().whereabouts(&projects)).unwrap();
        let (policy, now) = (ScalingPolicy::default(), world.clock.now());
        let mut pool = pool_of(3, &[], &records, &whereabouts, None, Waiting::default(), now);
        add_loads(&mut pool, &records, &whereabouts, &Minutes::default(), &policy, now);
        pool
    }
}

/// `AutoscalerMC.must-fail-only.cfg` is what happens without it: in every state of three servers and two apps, whatever
/// was decided before, a drain or a relief is applied only where the model allows it. A service on the server forbids the
/// drain (`AutoscalerServicesMC.must-fail-drain.cfg`) and no relief.
#[test]
fn still_valid_is_the_models_re_check_of_drains_and_reliefs() {
    for line in RULE {
        assert!(
            SPEC.contains(line),
            "the model's re-check changed, and this test holds the code to the old one: {line}"
        );
    }
    let mut refused_for_the_build = 0;
    for state in Model::all() {
        let pool = state.pool();
        let mut served = pool.clone();
        served.servers.iter_mut().for_each(|s| s.has_services = true);
        let on = |pool, decision: &Scaling| still_valid(decision, &ScalingPolicy::default(), pool);
        let valid = |decision: &Scaling| on(&pool, decision);
        let from_commits = Model { only: [false; 2], ..state };
        for (s, from) in SERVERS.iter().enumerate() {
            let drain = Scaling::Drain(id(from));
            assert_eq!(valid(&drain), state.drains(s), "{drain:?} in {state:?}");
            assert!(!on(&served, &drain), "{drain:?} of a server with a service in {state:?}");
            refused_for_the_build += usize::from(from_commits.drains(s) && !state.drains(s));
            for (a, t) in (0..2).flat_map(|a| (0..3).map(move |t| (a, t))) {
                let relief = Scaling::Relieve {
                    from: id(from),
                    to: id(SERVERS[t]),
                    project: prj(APPS[a]),
                    environment: EnvTarget::Production,
                };
                assert_eq!(valid(&relief), state.relieves(a, s, t), "{relief:?} in {state:?}");
                assert_eq!(on(&served, &relief), valid(&relief), "{relief:?} with services in {state:?}");
                refused_for_the_build +=
                    usize::from(from_commits.relieves(a, s, t) && !state.relieves(a, s, t));
            }
        }
    }
    assert!(refused_for_the_build > 1_000, "{refused_for_the_build} refused for the build alone");
}

#[path = "autoscaling_only_builds_reads_tests.rs"]
mod reads;

#[path = "autoscaling_builds_on_their_way_tests.rs"]
mod on_their_way;

#[path = "autoscaling_unread_tests.rs"]
mod unread;
