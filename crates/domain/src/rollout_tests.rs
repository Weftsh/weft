use proptest::prelude::*;

use super::*;

fn server(n: u32) -> ServerId {
    ServerId::parse(&format!("srv_{n}")).unwrap()
}

/// The first `count` servers whose cohort a stage reaches.
fn reached(rollout: &Rollout, count: usize) -> Vec<ServerId> {
    (0..10_000).map(server).filter(|s| rollout.reaches(s)).take(count).collect()
}

#[test]
fn spreads_servers_across_cohorts_and_keeps_each_in_place() {
    let cohorts: Vec<u8> = (0..1_000).map(|n| cohort(&server(n))).collect();
    assert!(cohorts.iter().all(|c| *c < 100));
    let in_canary = cohorts.iter().filter(|c| **c < 1).count();
    assert!((2..=25).contains(&in_canary), "about 1% of 1,000 servers: {in_canary}");
    assert_eq!(cohort(&server(7)), cohort(&server(7)));
}

#[test]
fn advances_a_stage_only_when_every_updated_server_is_healthy() {
    let mut rollout = Rollout::new("1.4.0");
    assert_eq!(rollout.advance(), Err(RolloutError::Waiting { waiting: 0 }), "nobody has it yet");
    let canary = reached(&rollout, 2);
    for s in &canary {
        rollout.updated(s);
    }
    rollout.report(&canary[0], Health::Healthy);
    assert_eq!(rollout.advance(), Err(RolloutError::Waiting { waiting: 1 }));
    rollout.report(&canary[1], Health::Healthy);
    assert_eq!(rollout.advance(), Ok(Stage::Early));
}

#[test]
fn halts_on_one_unhealthy_server_and_sends_updated_servers_back() {
    let mut rollout = Rollout::new("1.4.0");
    let canary = reached(&rollout, 1);
    rollout.updated(&canary[0]);
    rollout.report(&canary[0], Health::Unhealthy);
    assert_eq!(rollout.advance(), Err(RolloutError::Halted));
    assert!(rollout.rolls_back(&canary[0]));
    assert!(!rollout.reaches(&canary[0]), "a halted release reaches nobody");
}

#[test]
fn stops_everything_with_the_kill_switch() {
    let mut rollout = Rollout::new("1.4.0");
    let canary = reached(&rollout, 1);
    rollout.updated(&canary[0]);
    rollout.report(&canary[0], Health::Healthy);
    rollout.kill();
    assert_eq!(rollout.advance(), Err(RolloutError::Halted));
    assert!(rollout.rolls_back(&canary[0]));
    assert!(!rollout.rolls_back(&server(999_999)), "a server that never took it has nothing to undo");
}

proptest! {
    /// A release every server reports unhealthy never gets past the canary stage, whatever the order of
    /// updates, reports and attempts to advance.
    #[test]
    fn a_bad_release_never_passes_its_canary_stage(steps in prop::collection::vec((0u32..400, 0u8..3), 0..200)) {
        let mut rollout = Rollout::new("bad");
        for (n, action) in steps {
            let s = server(n);
            match action {
                0 if rollout.reaches(&s) => rollout.updated(&s),
                1 => rollout.report(&s, Health::Unhealthy),
                _ => { let _ = rollout.advance(); }
            }
            prop_assert_eq!(rollout.stage, Stage::Canary);
        }
    }
}
