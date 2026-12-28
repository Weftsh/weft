//! The autoscaler spreading a busy production across the team's servers, and ending its spread once they are quiet
//! (decision 0178), for a team with a cloud and for one without.

use std::slice::from_ref;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use weft_domain::{AccessPolicy, SpreadEvent, SpreadPhase};
use weft_ports::SpreadStore;

use super::turns::{another_wrote, looked_while};
use super::*;

impl World {
    /// The team's server `server`, calling in with 4096 MB and 2 processors, its agent taking spreads.
    fn taking_spreads(&self, server: &str) {
        let report =
            AgentReport { cpus: Some(2), takes_spreads: true, ..AgentReport::new("0.1.0", Some(4096)) };
        block_on(self.servers.seen(&id(server), &self.team, &report, self.clock.now())).unwrap();
    }

    fn spreads(&self) -> Vec<(String, String, SpreadPhase)> {
        let spreads = block_on(self.servers.spreads()).unwrap();
        spreads.into_iter().map(|s| (s.project.to_string(), s.server.to_string(), s.phase)).collect()
    }

    /// The team's cloud account gone: its servers are all its own.
    fn without_cloud(self) -> Self {
        block_on(self.autoscaling().cloud().disconnect(CloudKind::Hetzner)).unwrap();
        self
    }
}

/// shop alone on srv_own, using 90% of its two processors, and srv_two quiet: both agents take spreads.
fn busy_shop(mode: ScalingMode) -> (World, ProjectId) {
    let world = World::new(4096, "2", mode);
    world.clock.advance(Duration::from_secs(45));
    world.taking_spreads("srv_own");
    world.taking_spreads("srv_two");
    let shop = world.running("shop", "srv_own");
    world.used(&shop, "srv_own", 90);
    (world, shop)
}

const BUSY: &str = "srv_own's apps used 90%, 90% and 90% of its 2 processors in the last 3 minutes, above 80%; \
                    srv_two is quiet and has room for it";

fn spread_on_two(phase: SpreadPhase) -> Vec<(String, String, SpreadPhase)> {
    vec![("prj_shop".to_owned(), "srv_two".to_owned(), phase)]
}

#[test]
fn spreads_a_busy_servers_only_production_to_a_quiet_server_and_says_why() {
    let (world, _) = busy_shop(ScalingMode::On);
    let entry = world.tick().expect("it acts");
    assert_eq!(
        (entry.what.as_str(), entry.done),
        ("spreading shop's production from srv_own to srv_two", true)
    );
    assert_eq!(entry.why, BUSY);
    assert_eq!(world.spreads(), spread_on_two(SpreadPhase::Starting));
    assert!(block_on(world.servers.moving()).unwrap().is_empty(), "nothing moves");
    assert_eq!(world.machines(), 0, "and nothing is added");
    assert_eq!(world.tick(), None, "it cools down");
}

#[test]
fn only_says_where_it_would_spread_in_a_dry_run() {
    let (world, _) = busy_shop(ScalingMode::DryRun);
    let entry = world.tick().expect("it says");
    assert_eq!((entry.what.as_str(), entry.done), ("would spread an app from srv_own to srv_two", false));
    assert!(world.spreads().is_empty());
}

#[test]
fn spreads_nothing_for_a_team_that_turned_its_autoscaler_off() {
    let (world, _) = busy_shop(ScalingMode::Off);
    assert_eq!(world.tick(), None);
    assert!(world.spreads().is_empty());
}

#[test]
fn leaves_a_private_production_alone_on_its_busy_server() {
    let (world, shop) = busy_shop(ScalingMode::On);
    let private = AccessPolicy { private: true, ..AccessPolicy::default() };
    block_on(weft_testkit::with_access(&world.projects, &shop, &private)).unwrap();
    assert_eq!(
        world.tick(),
        None,
        "its callers reach it at one server, and a server added would not help it"
    );
    assert!(world.spreads().is_empty());
}

/// It uses nothing once its servers have ended it, but the minutes of before are read for a while.
#[test]
fn leaves_a_stopped_production_alone_on_its_busy_server_until_it_is_started() {
    let (world, shop) = busy_shop(ScalingMode::On);
    let name = ProjectSlug::parse("shop").unwrap();
    let runs = world.projects.forget_project(&world.team, &name).unwrap();
    let stopped = weft_testkit::stopped_project().stopped;
    block_on(world.projects.create(Project { stopped, ..runs })).unwrap();
    assert_eq!(world.tick(), None, "nothing of it runs, and a server added would not help it");
    assert!(world.spreads().is_empty());
    assert!(block_on(world.projects.start(&shop)).unwrap());
    let entry = world.tick().expect("it acts");
    assert_eq!(
        (entry.what.as_str(), entry.why.as_str()),
        ("spreading shop's production from srv_own to srv_two", BUSY)
    );
    assert_eq!(world.spreads(), spread_on_two(SpreadPhase::Starting));
}

#[test]
fn spreads_nothing_onto_a_server_whose_agent_says_nothing_of_spreads() {
    let (world, _) = busy_shop(ScalingMode::On);
    world.calls_in("srv_two", 2);
    let entry = world.tick().expect("it acts");
    assert!(
        entry.what.starts_with("added srv_"),
        "a server for the spread, as srv_two takes none: {entry:?}"
    );
    assert!(world.spreads().is_empty());
}

#[test]
fn a_team_with_no_cloud_spreads_across_its_own_servers() {
    let (world, _) = busy_shop(ScalingMode::On);
    let world = world.without_cloud();
    let entry = world.tick().expect("it acts");
    assert_eq!(
        (entry.what.as_str(), entry.why.as_str(), entry.done),
        ("spreading shop's production from srv_own to srv_two", BUSY, true)
    );
    assert_eq!(world.spreads(), spread_on_two(SpreadPhase::Starting));
    assert_eq!(world.tick(), None, "it cools down");
}

/// The look waited ten seconds to act, and went by the entries from before it.
#[test]
fn a_team_with_no_cloud_cools_down_from_a_spread_another_control_plane_made_in_the_wait() {
    for (others, wrote) in [(None, 1), (Some("spreading blog's production from srv_own to srv_two"), 0)] {
        let (world, _) = busy_shop(ScalingMode::On);
        let world = world.without_cloud();
        let looked = looked_while(&world, std::time::Duration::ZERO, || {
            others.into_iter().for_each(|what| another_wrote(&world, what, true));
        });
        assert_eq!((looked.0.len(), world.spreads().len()), (wrote, wrote), "{looked:?}");
    }
}

/// shop spread to srv_two by a team with no cloud, `phase` there, and twenty minutes on, both servers quiet.
fn quiet_after_spreading(phase: SpreadPhase) -> World {
    let (world, shop) = busy_shop(ScalingMode::On);
    quiet_later(world.without_cloud(), &shop, phase)
}

fn quiet_later(world: World, shop: &ProjectId, phase: SpreadPhase) -> World {
    world.tick().expect("it spreads");
    if phase == SpreadPhase::Serving {
        assert!(block_on(world.servers.advance_spread(shop, &id("srv_two"), SpreadEvent::Serve)).unwrap());
    }
    world.clock.advance(Duration::from_secs(20 * 60));
    world.taking_spreads("srv_own");
    world.taking_spreads("srv_two");
    world.used(shop, "srv_own", 10);
    world.used(shop, "srv_two", 10);
    world
}

const QUIET: &str = "shop's production's servers (srv_own and srv_two) used no more than 30% of their processors in \
                     each of the last 3 minutes, and its requests are not rising";

#[test]
fn ends_a_spread_still_starting_at_once_once_its_servers_are_quiet() {
    let world = quiet_after_spreading(SpreadPhase::Starting);
    let entry = world.tick().expect("it acts");
    assert_eq!(
        (entry.what.as_str(), entry.why.as_str()),
        ("stopped spreading shop's production to srv_two", QUIET)
    );
    assert!(world.spreads().is_empty());
}

#[test]
fn a_serving_spread_leaves_once_its_servers_are_quiet() {
    let world = quiet_after_spreading(SpreadPhase::Serving);
    let entry = world.tick().expect("it acts");
    assert_eq!((entry.what.as_str(), entry.why.as_str()), ("shop's production leaves srv_two", QUIET));
    assert_eq!(world.spreads(), spread_on_two(SpreadPhase::Leaving));
    world.clock.advance(Duration::from_secs(20 * 60));
    world.taking_spreads("srv_own");
    world.taking_spreads("srv_two");
    assert_eq!(world.tick(), None, "a leaving spread is not ended again");
}

/// While the log takes no entry a look changes nothing; the next one makes the change and says so, once.
fn acts_only_once_the_log_can_say_so(world: &World, what: &str, then: &[(String, String, SpreadPhase)]) {
    let (as_it_was, before) = (world.spreads(), world.entries());
    world.log_refuses();
    // With a cloud a look says what failed beside what it did; without one it fails.
    let look = world.autoscaling();
    let looked = block_on(look.tick(|_| Some(&world.cloud), &test_release()));
    assert!(looked.is_err() || looked.is_ok_and(|l| l.wrote.is_empty() && l.failed.len() == 1), "{what}");
    assert_eq!((world.spreads(), world.entries()), (as_it_was, before.clone()), "{what}: nothing changed");
    world.log_writes();
    let told = world.tick().expect("the next look acts");
    assert_eq!((told.what.as_str(), told.by.as_str(), told.done), (what, AUTOSCALER, true));
    assert_eq!(world.spreads(), then, "{what}");
    assert_eq!(world.tick(), None, "{what}: it rests after its entry");
    assert_eq!(world.entries()[before.len()..], [told.what], "one entry");
}

/// `StepToldMC.must-fail-split.cfg`, for a team with a cloud and for one without.
#[test]
fn a_spread_begins_only_once_the_log_can_say_so() {
    for cloud in [true, false] {
        let (world, _) = busy_shop(ScalingMode::On);
        let world = if cloud { world } else { world.without_cloud() };
        let what = "spreading shop's production from srv_own to srv_two";
        acts_only_once_the_log_can_say_so(&world, what, &spread_on_two(SpreadPhase::Starting));
    }
}

/// The same, for a spread that is gone at once and for one that leaves.
#[test]
fn a_spread_ends_only_once_the_log_can_say_so() {
    for cloud in [true, false] {
        for (phase, what, then) in [
            (SpreadPhase::Starting, "stopped spreading shop's production to srv_two", vec![]),
            (SpreadPhase::Serving, "shop's production leaves srv_two", spread_on_two(SpreadPhase::Leaving)),
        ] {
            let (world, shop) = busy_shop(ScalingMode::On);
            let world = if cloud { world } else { world.without_cloud() };
            acts_only_once_the_log_can_say_so(&quiet_later(world, &shop, phase), what, &then);
        }
    }
}

#[test]
fn a_team_with_no_cloud_moves_and_adds_nothing() {
    let world = World::new(4096, "2", ScalingMode::On).without_cloud();
    world.clock.advance(Duration::from_secs(45));
    world.calls_in("srv_own", 2);
    let shop = world.running("shop", "srv_own");
    let blog = world.running("blog", "srv_own");
    world.used(&shop, "srv_own", 60);
    world.used(&blog, "srv_own", 30);
    assert_eq!(world.tick(), None, "one server: nothing to spread to");
    world.calls_in("srv_two", 2);
    assert_eq!(world.tick(), None, "two, but neither takes spreads, and nothing moves for it");
    assert!(block_on(world.servers.moving()).unwrap().is_empty());
}

/// Its projects cannot be read, and the next read of placements or spreads would be seen.
#[test]
fn a_look_reads_nothing_of_where_apps_are_before_it_has_decided() {
    for cloud in [true, false] {
        let (world, _) = busy_shop(ScalingMode::On);
        let world = if cloud { world } else { world.without_cloud() };
        let rows = block_on(world.read_with_apps(from_ref(&world.team))).unwrap();
        let (seen, reads) = (Arc::new(AtomicBool::new(false)), world.servers.whole_reads());
        let read = Arc::clone(&seen);
        world.servers.after_the_next_read(move |_| read.store(true, Ordering::SeqCst));
        world.projects.fail(true);
        let again = || world.read_with_apps(from_ref(&world.team));
        let looked =
            block_on(world.autoscaling().tick_on(&rows, again, |_| Some(&world.cloud), &test_release()))
                .unwrap();
        let said: Vec<&str> = looked.wrote.iter().map(|entry| entry.what.as_str()).collect();
        assert_eq!(said, ["spreading shop's production from srv_own to srv_two"], "cloud: {cloud}");
        assert_eq!(
            (seen.load(Ordering::SeqCst), world.servers.whole_reads()),
            (false, reads),
            "cloud: {cloud}"
        );
    }
}
