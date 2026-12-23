//! One deploy of an app at a time, the older one first, on whichever servers they are built.

use super::*;

#[test]
fn the_apps_server_leaves_a_deploy_to_its_builder_and_takes_other_jobs_meanwhile() {
    let world = World::new();
    let first = world.deploy("shop");
    let ahead = world.asks("srv_2").job.unwrap();
    let newer = world.deploy("shop");
    world.comes_back();
    assert_eq!(world.asks("srv_1").job, None, "neither the one srv_2 holds nor the one after it");
    assert_eq!(world.asks("srv_3").job, None, "nor is the newer one built ahead");
    let blog = world.deploy("blog");
    assert_eq!(world.given_its_own("srv_1"), Some((blog, false)), "another app's");
    world.reports(&world.held_by("srv_1").unwrap(), "srv_1", BuildEnd::Ready);
    world.reports(&ahead, "srv_2", BuildEnd::Ready);
    assert_eq!(world.given_its_own("srv_1"), Some((first, true)));
    assert_eq!(world.asks("srv_3").job, None, "srv_1 is at work on the older one, which has not ended");
    world.reports(&world.held_by("srv_1").unwrap(), "srv_1", BuildEnd::Ready);
    assert_eq!(world.given_its_own("srv_1"), Some((newer, false)));
}

#[test]
fn a_second_deploy_is_built_ahead_once_the_first_has_ended() {
    let world = World::new();
    world.deploy("shop");
    let ahead = world.asks("srv_2").job.unwrap();
    let second = world.deploy("shop");
    assert_eq!(world.asks("srv_3").job, None);
    let failed = BuildEnd::Failed("npm run build exited with 1".to_owned());
    assert_eq!(world.reports(&ahead, "srv_2", failed), RevisionStatus::Failed);
    assert_eq!(world.given_ahead("srv_3"), Some(second.clone()), "srv_1 is at work on blog still");
    world.comes_back();
    assert_eq!(world.asks("srv_1").job, None, "the first is closed, the second srv_3's");
    world.reports(&world.held_by("srv_3").unwrap(), "srv_3", BuildEnd::Ready);
    assert_eq!(world.given_its_own("srv_1"), Some((second, true)));
}

/// `srv_1` is building the first of two itself: that one waits no longer, and has not ended (`must-fail-overlap`).
#[test]
fn a_second_deploy_waits_while_the_apps_server_builds_the_first() {
    let world = World::new();
    world.comes_back();
    world.deploy("shop");
    assert!(world.given_its_own("srv_1").is_some());
    world.deploy("shop");
    assert_eq!(world.asks("srv_2").job, None);
}

/// Two build servers for a server without `build`, which hands every build over.
#[test]
fn a_second_build_server_is_given_nothing_until_the_first_deploy_has_ended() {
    let world = World::labelled(["prod,preview", "build", "build"]);
    world.comes_back();
    let [first, second] = [(); 2].map(|()| world.deploy("shop"));
    assert_eq!(world.asks("srv_1").job, None);
    let ahead = world.asks("srv_2").job.unwrap();
    assert_eq!(ahead.kind.revision(), &first);
    assert_eq!((world.asks("srv_1").job, world.asks("srv_3").job), (None, None), "it is being built");
    world.reports(&ahead, "srv_2", BuildEnd::Ready);
    assert_eq!(world.given_its_own("srv_1"), Some((first, true)));
    assert_eq!(world.asks("srv_3").job, None, "it is built, and not live yet");
    // Started again, it asks while its own lease lives: it does not build the second itself.
    assert_eq!(world.asks("srv_1").job, None);
    world.reports(&world.held_by("srv_1").unwrap(), "srv_1", BuildEnd::Ready);
    assert!(world.asks("srv_1").queued_ahead);
    assert_eq!(world.given_ahead("srv_3"), Some(second));
}

/// What it built is still in the bucket, and its `release:` command has run.
#[test]
fn a_build_made_ahead_counts_though_every_build_server_is_away_as_it_is_taken() {
    let world = World::labelled(["prod,preview", "build", "build"]);
    let shop = world.deploy("shop");
    let ahead = world.asks("srv_2").job.unwrap();
    world.reports(&ahead, "srv_2", BuildEnd::Ready);
    world.comes_back();
    world.clock.advance(Duration::from_secs(61));
    world.says("srv_1", "prod,preview", X86);
    assert_eq!(world.given_its_own("srv_1"), Some((shop, true)));
}

/// What a control plane that stopped between the two writes of a deploy left: a deployment that is `building`, and no
/// build of it queued. Nothing ends it, so it would hold back every later deploy of the app for good.
#[test]
fn a_deployment_whose_build_was_never_queued_holds_no_deploy_back() {
    for labels in [EVERY, "prod,preview"] {
        let world = World::labelled([labels, "build", "build"]);
        let left = block_on(world.builds().deployments().start(&project("shop"), "main", None)).unwrap();
        let shop = world.deploy("shop");
        assert_eq!(world.given_ahead("srv_2"), Some(shop), "{labels}: srv_1 is at work on blog");
        assert_eq!(world.revision(&left.id).status, RevisionStatus::Building, "{labels}");
    }
    let world = World::labelled(["prod,preview", "build", "build"]);
    world.comes_back();
    block_on(world.builds().deployments().start(&project("shop"), "main", None)).unwrap();
    let shop = world.deploy("shop");
    assert_eq!(world.asks("srv_1").job, None, "it hands the build over, as ever");
    assert_eq!(world.given_ahead("srv_2"), Some(shop));
}

/// The queue holds a build's end until its deployment has ended with it, and may have it built again: until then the
/// next one waits. One it let go of long ago, its deployment `building` still, is nobody's to end.
#[test]
fn a_deploy_whose_end_is_not_written_yet_comes_first_until_the_queue_lets_go_of_it() {
    let world = World::labelled(["prod,preview", "build", "build"]);
    world.comes_back();
    world.clock.advance(Duration::from_secs(61));
    world.says("srv_1", "prod,preview", X86);
    let first = world.deploy("shop");
    assert_eq!(world.given_its_own("srv_1"), Some((first.clone(), false)), "no build server is online");
    world.call_in();
    let second = world.deploy("shop");
    let job = world.held_by("srv_1").unwrap();
    world.deployments.lose_write(1);
    let (builds, srv_1) = (world.builds(), server("srv_1"));
    let report = builds.report(&job.id, &srv_1, BuildEnd::Ready, Vec::new(), None, None);
    assert!(block_on(report).is_err());
    assert_eq!(world.revision(&first).status, RevisionStatus::Building);
    let claim = world.asks("srv_1");
    assert!(!claim.queued_ahead, "the first has not ended: {claim:?}");
    block_on(world.jobs.told(&job.id)).unwrap();
    assert_eq!(world.asks("srv_1").job, None);
    assert_eq!(world.given_ahead("srv_2"), Some(second));
}

/// A build is queued again when its deployment never heard of its end (`builds_end.rs`), and the report that was only
/// slow then keeps it ready all the same. Its job is over with nothing left to do: the server that asks closes it, and
/// goes on to the newer deploy, or hands that over.
#[test]
fn a_deploy_kept_ready_while_its_build_is_queued_again_is_closed_and_holds_nothing_back() {
    for (labels, asked) in [(EVERY, false), (EVERY, true), ("prod,preview", false), ("prod,preview", true)] {
        let world = World::labelled([labels, "build", "build"]);
        let first = world.deploy("shop");
        if asked && labels != EVERY {
            // Its prebuild is queued when the report lands: nobody builds that one any more.
            world.comes_back();
            assert_eq!(world.asks("srv_1").job, None);
        }
        world.is_kept_ready(&first);
        let second = world.deploy("shop");
        if labels == EVERY {
            if !asked {
                world.comes_back();
                assert_eq!(world.given_its_own("srv_1"), Some((second, false)));
                continue;
            }
        } else {
            if !asked {
                world.comes_back();
            }
            assert_eq!(
                world.asks("srv_1").job,
                None,
                "asked {asked}: it closes the first, and hands the second over"
            );
        }
        assert_eq!(world.given_ahead("srv_2"), Some(second.clone()), "{labels}, asked {asked}");
        world.reports(&world.held_by("srv_2").unwrap(), "srv_2", BuildEnd::Ready);
        if labels == EVERY {
            world.comes_back();
        }
        assert_eq!(world.given_its_own("srv_1"), Some((second, true)), "{labels}, asked {asked}");
        world.reports(&world.held_by("srv_1").unwrap(), "srv_1", BuildEnd::Ready);
        assert_eq!(world.waiting(), [], "{labels}, asked {asked}");
    }
}

/// Its builder runs the `release:` command still, whatever its deployment says.
#[test]
fn a_deploy_kept_ready_while_its_builder_is_at_work_comes_first_until_the_builder_is_done() {
    for labels in [EVERY, "prod,preview"] {
        let world = World::labelled([labels, "build", "build"]);
        let first = world.deploy("shop");
        assert_eq!(world.given_ahead("srv_2"), Some(first.clone()));
        world.is_kept_ready(&first);
        let second = world.deploy("shop");
        assert_eq!(world.asks("srv_3").job, None, "{labels}: srv_2 is building the first");
        world.reports(&world.held_by("srv_2").unwrap(), "srv_2", BuildEnd::Ready);
        assert_eq!(world.given_ahead("srv_3"), Some(second), "{labels}");
    }
}

/// What became of its prebuild is nothing to a deployment that has ended: it stays ready, and its job is closed.
#[test]
fn a_deploy_kept_ready_whose_builders_went_quiet_stays_ready_and_its_job_is_closed() {
    let world = World::labelled(["prod,preview", "build", "build"]);
    let first = world.deploy("shop");
    for attempt in 1..=POLICY.max_attempts {
        assert_eq!(world.given_ahead("srv_2"), Some(first.clone()));
        if attempt == POLICY.max_attempts {
            world.is_kept_ready(&first);
        }
        world.goes_quiet("srv_2");
        drop(block_on(world.builds().expire()).unwrap());
        world.call_in();
    }
    world.comes_back();
    assert_eq!(world.asks("srv_1").job, None);
    assert_eq!(world.revision(&first).status, RevisionStatus::Ready);
    assert_eq!(world.waiting(), []);
}
