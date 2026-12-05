use proptest::prelude::*;

use super::*;

fn server(n: u32) -> ServerId {
    ServerId::parse(&format!("srv_{n}")).unwrap()
}

/// `count` servers, all running 1.3.0, and the order a rollout to 1.4.0 moves them in.
fn fleet(rollout: &Rollout, count: u32) -> Vec<ServerId> {
    let servers: Vec<ServerId> = (0..count).map(server).collect();
    rollout.moves(servers.iter().map(|s| (s, "1.3.0")))
}

/// Every server the current stage tells to take the release, recorded as taking it.
fn take_stage(rollout: &mut Rollout, moved: &[ServerId]) -> Vec<ServerId> {
    let told: Vec<ServerId> = moved
        .iter()
        .filter(|s| rollout.instruction(s, "1.3.0", moved) == Some(Instruction::Take))
        .cloned()
        .collect();
    for s in &told {
        rollout.took(s, "1.3.0", 100);
    }
    told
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
fn reaches_at_least_one_server_in_every_stage_however_few_there_are() {
    assert_eq!((Stage::Canary.reach(1), Stage::Early.reach(1), Stage::All.reach(1)), (1, 1, 1));
    assert_eq!((Stage::Canary.reach(4), Stage::Early.reach(4), Stage::All.reach(4)), (1, 1, 4));
    assert_eq!((Stage::Canary.reach(250), Stage::Early.reach(250), Stage::All.reach(250)), (3, 25, 250));
    assert_eq!(Stage::Canary.reach(0), 0, "nobody to move");
}

#[test]
fn moves_the_servers_on_another_version_and_leaves_those_installed_on_it() {
    let rollout = Rollout::new("1.4.0", 0);
    let (old, fresh) = (server(1), server(2));
    let moved = rollout.moves([(&old, "1.3.0"), (&fresh, "1.4.0")]);
    assert_eq!(moved, vec![old.clone()]);
    assert_eq!(rollout.instruction(&fresh, "1.4.0", &moved), None);
    assert_eq!(rollout.instruction(&old, "1.3.0", &moved), Some(Instruction::Take), "the canary, alone");
}

#[test]
fn advances_a_stage_only_when_every_server_it_reaches_runs_it() {
    let mut rollout = Rollout::new("1.4.0", 0);
    assert_eq!(rollout.advance(&[]), Err(RolloutError::Waiting { waiting: 0 }), "nobody to move");
    let moved = fleet(&rollout, 250);
    assert_eq!(rollout.advance(&moved), Err(RolloutError::Waiting { waiting: 3 }), "nobody has it yet");
    let canary = take_stage(&mut rollout, &moved);
    assert_eq!(canary.len(), 3);
    rollout.heard(&canary[0], "1.4.0", None);
    rollout.heard(&canary[1], "1.4.0", None);
    assert_eq!(rollout.advance(&moved), Err(RolloutError::Waiting { waiting: 1 }));
    rollout.heard(&canary[2], "1.4.0", None);
    assert_eq!(rollout.advance(&moved), Ok(Stage::Early));
    assert_eq!(
        rollout.advance(&moved),
        Err(RolloutError::Waiting { waiting: 22 }),
        "early is not passed before the servers it reaches take the release"
    );
    let early = take_stage(&mut rollout, &moved);
    assert_eq!(early.len(), 22, "early reaches 25 of 250, three of them already moved");
    for s in &early {
        rollout.heard(s, "1.4.0", None);
    }
    assert_eq!(rollout.advance(&moved), Ok(Stage::All));
    assert_eq!(rollout.advance(&moved), Err(RolloutError::Complete));
}

#[test]
fn gives_the_answer_again_to_a_server_that_took_it_and_still_runs_the_old_version() {
    let mut rollout = Rollout::new("1.4.0", 0);
    let moved = fleet(&rollout, 4);
    let canary = take_stage(&mut rollout, &moved);
    rollout.heard(&canary[0], "1.3.0", None);
    assert_eq!(
        rollout.instruction(&canary[0], "1.3.0", &moved),
        Some(Instruction::Take),
        "its answer was lost"
    );
    assert_eq!(rollout.advance(&moved), Err(RolloutError::Waiting { waiting: 1 }));
}

#[test]
fn halts_when_a_server_goes_back_from_the_release_and_sends_the_others_back() {
    let mut rollout = Rollout::new("1.4.0", 0);
    let moved = fleet(&rollout, 250);
    let canary = take_stage(&mut rollout, &moved);
    rollout.heard(&canary[0], "1.4.0", None);
    rollout.heard(&canary[1], "1.3.0", Some(("1.4.0", "it did not start three times")));
    assert_eq!(rollout.advance(&moved), Err(RolloutError::Halted));
    assert_eq!(
        rollout.halted_because.as_deref(),
        Some(format!("{} did not run 1.4.0: it did not start three times", canary[1]).as_str()),
        "the halt names the server"
    );
    let detail = rollout.taken()[&canary[1]].detail.clone();
    assert_eq!(
        detail.as_deref(),
        Some("did not run 1.4.0: it did not start three times"),
        "its own row does not"
    );
    assert_eq!(rollout.instruction(&canary[0], "1.4.0", &moved), Some(Instruction::GoBack));
    assert_eq!(rollout.instruction(&canary[2], "1.3.0", &moved), None, "it never ran it");
    assert_eq!(rollout.instruction(&moved[100], "1.3.0", &moved), None, "a halted release reaches nobody");
}

#[test]
fn counts_a_server_silent_for_ten_minutes_after_taking_it_as_unhealthy() {
    let mut rollout = Rollout::new("1.4.0", 0);
    let moved = fleet(&rollout, 4);
    let canary = take_stage(&mut rollout, &moved);
    rollout.overdue(100 + TAKE_WITHIN_SECONDS - 1);
    assert!(!rollout.halted);
    rollout.overdue(100 + TAKE_WITHIN_SECONDS);
    assert!(rollout.halted);
    assert_eq!(rollout.taken()[&canary[0]].health, Some(Health::Unhealthy));
    let detail = rollout.taken()[&canary[0]].detail.clone();
    assert_eq!(detail.as_deref(), Some("took 1.4.0 and has not called in on it within ten minutes"));
    let why = rollout.halted_because.clone().unwrap_or_default();
    assert!(why.starts_with(&format!("{} took 1.4.0", canary[0])), "{why}");
}

#[test]
fn stops_everything_with_the_kill_switch() {
    let mut rollout = Rollout::new("1.4.0", 0);
    let moved = fleet(&rollout, 4);
    let canary = take_stage(&mut rollout, &moved);
    rollout.heard(&canary[0], "1.4.0", None);
    rollout.kill();
    assert_eq!(rollout.advance(&moved), Err(RolloutError::Halted));
    assert_eq!(rollout.halted_because.as_deref(), Some("halted with `weft agents halt`"));
    assert_eq!(rollout.instruction(&canary[0], "1.4.0", &moved), Some(Instruction::GoBack));
    assert_eq!(rollout.instruction(&canary[0], "1.3.0", &moved), None, "back already");
}

proptest! {
    /// A release every server goes back from never gets past the canary stage, whatever the order of claims,
    /// silences and attempts to advance.
    #[test]
    fn a_bad_release_never_passes_its_canary_stage(steps in prop::collection::vec((0u32..40, 0u8..3, 0u64..2_000), 0..200)) {
        let mut rollout = Rollout::new("bad", 0);
        let servers: Vec<ServerId> = (0..40).map(server).collect();
        let moved = rollout.moves(servers.iter().map(|s| (s, "good")));
        for (n, action, now) in steps {
            let s = server(n);
            match action {
                0 if rollout.instruction(&s, "good", &moved) == Some(Instruction::Take) => rollout.took(&s, "good", now),
                1 => rollout.heard(&s, "good", Some(("bad", "it did not start"))),
                _ => { rollout.overdue(now); let _ = rollout.advance(&moved); }
            }
            prop_assert_eq!(rollout.stage, Stage::Canary);
        }
    }
}

#[test]
fn stages_and_health_are_stored_by_name_and_read_back() {
    for stage in [Stage::Canary, Stage::Early, Stage::All] {
        assert_eq!(Stage::parse(stage.as_str()), Some(stage));
    }
    for health in [Health::Healthy, Health::Unhealthy] {
        assert_eq!(Health::parse(health.as_str()), Some(health));
    }
    assert_eq!(Stage::parse("half"), None);
    assert_eq!(Health::parse("fine"), None);
}
