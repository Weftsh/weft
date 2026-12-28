//! What the autoscaler does while what one app's production serves does not read back, as a row a newer release wrote does
//! not to this one: nothing with that app, and with the next what it would do if that app were not there. By the pool alone
//! the app that does not read always comes first, whether the team has a bucket, none, or that cannot be told.

use super::*;

const BUCKETS: [Option<bool>; 3] = [NO_BUCKET, UNREAD, BUCKET];

/// srv_own runs shop, the busiest, and blog, and is busy; srv_two is quiet, with room. Both apps are of a commit.
fn busy_of_commits() -> World {
    let world = World::new(4096, "3", ScalingMode::On);
    world.clock.advance(Duration::from_secs(45));
    world.calls_in("srv_own", 2);
    for (app, percent) in [("shop", 60), ("blog", 30)] {
        world.serving(app, "srv_own", COMMIT);
        world.used(&prj(app), "srv_own", percent);
    }
    world.calls_in("srv_two", 2);
    world
}

#[test]
fn moves_the_next_app_off_a_busy_server() {
    for bucket in BUCKETS {
        for (unread, app) in [(false, "shop"), (true, "blog")] {
            let world = busy_of_commits();
            world.deployments.unread_alias(&prj("shop"), unread);
            let said = world.looks(bucket);
            assert_eq!(
                said,
                Some(format!("moving {app}'s production from srv_own to srv_two")),
                "{bucket:?}"
            );
        }
    }
}

#[test]
fn spreads_the_next_production() {
    for bucket in BUCKETS {
        for (unread, app) in [(false, "shop"), (true, "blog")] {
            let world = busy_of_commits();
            world.takes_spreads("srv_own");
            world.takes_spreads("srv_two");
            world.deployments.unread_alias(&prj("shop"), unread);
            let said = world.looks(bucket);
            let spreads = format!("spreading {app}'s production from srv_own to srv_two");
            assert_eq!(said, Some(spreads), "{bucket:?}");
        }
    }
}

#[test]
fn evens_servers_out_with_the_next_app() {
    for bucket in BUCKETS {
        for (unread, app) in [(false, "blog"), (true, "docs")] {
            let world = World::new(1024, "2", ScalingMode::On);
            world.calling("srv_own", 1024);
            world.serving("blog", "srv_own", COMMIT);
            world.serving("docs", "srv_own", COMMIT);
            world.calling("srv_z", 4096);
            world.deployments.unread_alias(&prj("blog"), unread);
            let said = world.looks(bucket);
            assert_eq!(said, Some(format!("moving {app}'s production from srv_own to srv_z")), "{bucket:?}");
        }
    }
}

/// The app that does not read is the only one: nothing is done with it, and the look fails nothing.
#[test]
fn does_nothing_with_the_app_alone_until_it_reads() {
    for bucket in BUCKETS {
        let world = World::new(4096, "2", ScalingMode::On);
        world.clock.advance(Duration::from_secs(45));
        world.takes_spreads("srv_own");
        world.takes_spreads("srv_two");
        world.serving("shop", "srv_own", COMMIT);
        world.used(&prj("shop"), "srv_own", 90);
        world.deployments.unread_alias(&prj("shop"), true);
        world.says_nothing_in_three_looks(bucket);
        world.deployments.unread_alias(&prj("shop"), false);
        let said = world.looks(bucket);
        assert_eq!(
            said.as_deref(),
            Some("spreading shop's production from srv_own to srv_two"),
            "{bucket:?}"
        );
    }
}

#[test]
fn a_store_that_does_not_answer_fails_the_look_and_books_nothing() {
    for bucket in BUCKETS {
        let world = busy_of_commits();
        world.deployments.fail_reads(true);
        let kept = held_where(bucket);
        let autoscaling = Autoscaling { bucket, kept: &kept, ..world.autoscaling() };
        let looked = block_on(autoscaling.tick(|_| Some(&world.cloud), &test_release()));
        assert!(format!("{looked:?}").contains("the connection was lost"), "{bucket:?}: {looked:?}");
        assert!(block_on(world.servers.moving()).unwrap().is_empty());
    }
}
