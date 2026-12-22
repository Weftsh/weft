use proptest::prelude::*;

use super::*;

fn server(n: u32) -> ServerId {
    ServerId::parse(&format!("srv_{n}")).unwrap()
}

fn team(n: u32) -> TeamId {
    TeamId::parse(&format!("team_{n}")).unwrap()
}

/// A control plane that has heard claims without a gap since long before `now`.
fn all_along(now: u64) -> Listening {
    let mut listening = Listening::default();
    let gap = usize::try_from(LISTENING_GAP_SECONDS).unwrap();
    for at in (0..=now).step_by(gap) {
        listening.heard(at);
    }
    listening
}

/// `count` servers, all running 1.3.0, and the order a rollout to 1.4.0 moves them in, shared out among `teams`.
fn fleet_of(rollout: &Rollout, count: u32, teams: u32) -> Vec<Moved> {
    let servers: Vec<(ServerId, TeamId)> = (0..count).map(|n| (server(n), team(n % teams))).collect();
    rollout.moves(servers.iter().map(|(s, t)| (s, t, "1.3.0")))
}

/// One team's servers, as a control plane that has one team moves them.
fn fleet(rollout: &Rollout, count: u32) -> Vec<Moved> {
    fleet_of(rollout, count, 1)
}

/// What `m`, running `runs`, is told at `now`.
fn told(rollout: &Rollout, m: &Moved, runs: &str, moved: &[Moved], now: u64) -> Option<Instruction> {
    rollout.instruction((&m.server, &m.team), runs, moved, now)
}

/// Every server the current stage tells to take the release at `now`, recorded as taking it.
fn take_at(rollout: &mut Rollout, moved: &[Moved], now: u64) -> Vec<Moved> {
    let told: Vec<Moved> = moved
        .iter()
        .filter(|m| told(rollout, m, "1.3.0", moved, now) == Some(Instruction::Take))
        .cloned()
        .collect();
    for m in &told {
        rollout.took((&m.server, &m.team), "1.3.0", now);
    }
    told
}

fn take_stage(rollout: &mut Rollout, moved: &[Moved]) -> Vec<Moved> {
    take_at(rollout, moved, 100)
}

/// `m` goes back from the release, saying why, and the control plane takes it in.
fn fails(rollout: &mut Rollout, m: &Moved, moved: &[Moved]) {
    rollout.heard(&m.server, "1.3.0", Some(("1.4.0", "it did not start")));
    rollout.settle(moved, 100);
}

/// `m` calls in on the release, and the control plane takes it in.
fn runs_it(rollout: &mut Rollout, m: &Moved, moved: &[Moved]) {
    rollout.heard(&m.server, "1.4.0", None);
    rollout.settle(moved, 100);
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
    let ours = team(0);
    let moved = rollout.moves([(&old, &ours, "1.3.0"), (&fresh, &ours, "1.4.0")]);
    assert_eq!(moved, vec![Moved { server: old.clone(), team: ours.clone() }]);
    assert_eq!(rollout.instruction((&fresh, &ours), "1.4.0", &moved, 0), None);
    let told = rollout.instruction((&old, &ours), "1.3.0", &moved, 0);
    assert_eq!(told, Some(Instruction::Take), "the canary, alone");
}

#[test]
fn reaches_the_operators_own_servers_before_any_other_teams() {
    let rollout = Rollout::new("1.4.0", 0);
    let ids: Vec<ServerId> = (0..40).map(server).collect();
    let (theirs, ours) = (team(1), TeamId::first());
    let of = |s: &ServerId| if *s == ids[7] || *s == ids[9] { &ours } else { &theirs };
    let moved = rollout.moves(ids.iter().map(|s| (s, of(s), "1.3.0")));
    let first: BTreeSet<&ServerId> = moved.iter().take(2).map(|m| &m.server).collect();
    assert_eq!(first, BTreeSet::from([&ids[7], &ids[9]]));
}

#[test]
fn advances_a_stage_only_when_every_server_it_reaches_runs_it() {
    let mut rollout = Rollout::new("1.4.0", 0);
    assert_eq!(rollout.advance(&[], 0), Err(RolloutError::Waiting { waiting: 0 }), "nobody to move");
    let moved = fleet(&rollout, 250);
    assert_eq!(rollout.advance(&moved, 100), Err(RolloutError::Waiting { waiting: 3 }), "nobody has it yet");
    let canary = take_stage(&mut rollout, &moved);
    assert_eq!(canary.len(), 3);
    rollout.heard(&canary[0].server, "1.4.0", None);
    rollout.heard(&canary[1].server, "1.4.0", None);
    assert_eq!(rollout.advance(&moved, 100), Err(RolloutError::Waiting { waiting: 1 }));
    rollout.heard(&canary[2].server, "1.4.0", None);
    assert_eq!(rollout.advance(&moved, 100), Ok(Stage::Early));
    assert_eq!(
        rollout.advance(&moved, 100),
        Err(RolloutError::Waiting { waiting: 22 }),
        "early is not passed before the servers it reaches take the release"
    );
    let early = take_stage(&mut rollout, &moved);
    assert_eq!(early.len(), 22, "early reaches 25 of 250, three of them already moved");
    for s in &early {
        rollout.heard(&s.server, "1.4.0", None);
    }
    assert_eq!(rollout.advance(&moved, 100), Ok(Stage::All));
    assert_eq!(rollout.advance(&moved, 100), Err(RolloutError::Complete));
}

#[test]
fn gives_the_answer_again_to_a_server_that_took_it_and_still_runs_the_old_version() {
    let mut rollout = Rollout::new("1.4.0", 0);
    let moved = fleet(&rollout, 4);
    let canary = take_stage(&mut rollout, &moved);
    rollout.heard(&canary[0].server, "1.3.0", None);
    assert_eq!(
        told(&rollout, &canary[0], "1.3.0", &moved, 100),
        Some(Instruction::Take),
        "its answer was lost"
    );
    assert_eq!(rollout.advance(&moved, 100), Err(RolloutError::Waiting { waiting: 1 }));
}

#[test]
fn one_unhealthy_server_stops_the_release_for_its_whole_team_and_sends_the_others_back() {
    let mut rollout = Rollout::new("1.4.0", 0);
    let moved = fleet(&rollout, 250);
    let canary = take_stage(&mut rollout, &moved);
    runs_it(&mut rollout, &canary[0], &moved);
    assert_eq!(rollout.stopped(&moved), None);
    rollout.heard(&canary[1].server, "1.3.0", Some(("1.4.0", "it did not start three times")));
    rollout.settle(&moved, 100);
    assert_eq!(rollout.stage, Stage::Canary);
    assert_eq!(
        rollout.stopped(&moved).as_deref(),
        Some(format!("{} did not run 1.4.0: it did not start three times", canary[1].server).as_str()),
        "why it stopped names the server"
    );
    let detail = rollout.taken()[&canary[1].server].detail.clone();
    assert_eq!(
        detail.as_deref(),
        Some("did not run 1.4.0: it did not start three times"),
        "its own row does not"
    );
    assert_eq!(told(&rollout, &canary[0], "1.4.0", &moved, 100), Some(Instruction::GoBack));
    assert_eq!(told(&rollout, &canary[2], "1.3.0", &moved, 100), None, "it never ran it");
    assert_eq!(told(&rollout, &moved[100], "1.3.0", &moved, 100), None, "a stopped release reaches nobody");
}

#[test]
fn counts_a_server_silent_for_ten_minutes_after_taking_it_as_unhealthy() {
    let mut rollout = Rollout::new("1.4.0", 0);
    let moved = fleet(&rollout, 4);
    let canary = take_stage(&mut rollout, &moved);
    rollout.overdue(100 + TAKE_WITHIN_SECONDS - 1, &all_along(100 + TAKE_WITHIN_SECONDS - 1));
    assert_eq!(rollout.stopped(&moved), None);
    rollout.overdue(100 + TAKE_WITHIN_SECONDS, &all_along(100 + TAKE_WITHIN_SECONDS));
    let why = rollout.stopped(&moved).unwrap_or_default();
    assert!(why.starts_with(&format!("{} took 1.4.0", canary[0].server)), "{why}");
    assert_eq!(rollout.taken()[&canary[0].server].health, Some(Health::Unhealthy));
    let detail = rollout.taken()[&canary[0].server].detail.clone();
    assert_eq!(detail.as_deref(), Some("took 1.4.0 and has not called in on it within ten minutes"));
}

/// The attack: a server of one team takes the release in a rollout every other team's servers have taken, then says it
/// went back from it.
#[test]
fn one_teams_server_never_sends_another_teams_servers_back() {
    let mut rollout = Rollout::new("1.4.0", 0);
    let moved = fleet_of(&rollout, 40, 10);
    while rollout.taken().len() < 40 {
        for m in take_stage(&mut rollout, &moved) {
            runs_it(&mut rollout, &m, &moved);
        }
    }
    assert_eq!(rollout.stage, Stage::All);
    let theirs = Moved { server: server(900), team: team(3) };
    assert_eq!(
        told(&rollout, &theirs, "0.0.1", &[], 100),
        Some(Instruction::Take),
        "it reaches everyone now"
    );
    rollout.took((&theirs.server, &theirs.team), "0.0.1", 100);
    fails(&mut rollout, &theirs, &moved);
    assert!(!rollout.halted);
    assert_eq!(rollout.held_back(), BTreeSet::from([&theirs.team]));
    for m in &moved {
        let back = (m.team == theirs.team).then_some(Instruction::GoBack);
        assert_eq!(told(&rollout, m, "1.4.0", &[], 100), back, "{} of {}", m.server, m.team);
    }
}

#[test]
fn a_canary_that_fails_gives_its_place_to_another_teams_server_and_a_second_team_halts_it() {
    let mut rollout = Rollout::new("1.4.0", 0);
    let moved = fleet_of(&rollout, 20, 4);
    let first = take_stage(&mut rollout, &moved);
    assert_eq!(first.len(), 1);
    fails(&mut rollout, &first[0], &moved);
    assert_eq!((rollout.stopped(&moved), rollout.stage), (None, Stage::Canary));
    let second = take_stage(&mut rollout, &moved);
    assert_eq!(second.len(), 1, "one more, of another team");
    assert_ne!(second[0].team, first[0].team);
    fails(&mut rollout, &second[0], &moved);
    assert!(rollout.halted, "two teams say so");
    assert_eq!(rollout.stage, Stage::Canary);
    assert!(take_stage(&mut rollout, &moved).is_empty(), "nobody else tries it");
}

#[test]
fn halts_for_everyone_only_when_a_quarter_of_the_teams_that_took_it_were_unhealthy() {
    let mut rollout = Rollout::new("1.4.0", 0);
    let moved = fleet_of(&rollout, 12, 12);
    while rollout.stage != Stage::All {
        for m in take_stage(&mut rollout, &moved) {
            runs_it(&mut rollout, &m, &moved);
        }
    }
    let rest = take_stage(&mut rollout, &moved);
    assert_eq!(rollout.taken().len(), 12);
    fails(&mut rollout, &rest[0], &moved);
    fails(&mut rollout, &rest[1], &moved);
    assert!(!rollout.halted, "two of twelve teams");
    let well = rest[3].clone();
    runs_it(&mut rollout, &well, &moved);
    assert_eq!(told(&rollout, &well, "1.4.0", &[], 100), None);
    fails(&mut rollout, &rest[2], &moved);
    assert!(rollout.halted, "three of twelve");
    assert_eq!(told(&rollout, &well, "1.4.0", &[], 100), Some(Instruction::GoBack));
}

/// A server away while the rest moved comes back an hour later, takes the release and dies.
#[test]
fn a_server_that_fails_once_the_rollout_has_finished_fails_alone() {
    let mut rollout = Rollout::new("1.4.0", 0);
    let moved = fleet(&rollout, 3);
    while rollout.taken().len() < 3 {
        for m in take_stage(&mut rollout, &moved) {
            runs_it(&mut rollout, &m, &moved);
        }
    }
    let late = Moved { server: server(900), team: team(0) };
    let now = 100 + QUIET_SECONDS;
    assert_eq!(told(&rollout, &late, "1.2.0", &[], now), Some(Instruction::Take));
    // Recorded by a control plane whose clock is behind the one that finished it.
    rollout.took((&late.server, &late.team), "1.2.0", now);
    rollout.took((&server(901), &team(0)), "1.2.0", now - 50);
    rollout.heard(&late.server, "1.2.0", Some(("1.4.0", "it did not start")));
    rollout.overdue(now + TAKE_WITHIN_SECONDS, &all_along(now + TAKE_WITHIN_SECONDS));
    rollout.settle(&[], now + TAKE_WITHIN_SECONDS);
    assert_eq!((rollout.finished_at, rollout.stopped(&moved)), (Some(now), None));
    assert!(moved.iter().all(|m| told(&rollout, m, "1.4.0", &[], now).is_none()), "nobody else goes back");
    rollout.kill();
    assert!(moved.iter().all(|m| told(&rollout, m, "1.4.0", &[], now) == Some(Instruction::GoBack)));
}

/// The attack: the server the canary reaches first keeps calling in and never asks for work, so never takes it.
#[test]
fn a_server_that_never_takes_it_holds_a_stage_an_hour_at_most() {
    let mut rollout = Rollout::new("1.4.0", 0);
    let moved = fleet_of(&rollout, 20, 4);
    let (idle, rest) = moved.split_first().unwrap();
    let take = |rollout: &mut Rollout, now: u64| -> Option<Moved> {
        let next = rest.iter().find(|m| told(rollout, m, "1.3.0", &moved, now) == Some(Instruction::Take))?;
        rollout.took((&next.server, &next.team), "1.3.0", now);
        rollout.heard(&next.server, "1.4.0", None);
        rollout.settle(&moved, now);
        Some(next.clone())
    };
    assert_eq!(take(&mut rollout, QUIET_SECONDS - 1), None, "it waits for {}", idle.server);
    let first = take(&mut rollout, QUIET_SECONDS).expect("another stands in");
    assert!(first.team != idle.team || first.server != idle.server);
    rollout.settle(&moved, 2 * QUIET_SECONDS);
    assert_eq!(rollout.stage, Stage::Early, "as many run it as the canary is");
    while rollout.stage != Stage::All {
        let last = rollout.taken().values().map(|t| t.at).max().unwrap_or_default();
        assert!(take(&mut rollout, last + QUIET_SECONDS).is_some());
        rollout.settle(&moved, last + 2 * QUIET_SECONDS);
        assert!(last < 4 * QUIET_SECONDS, "an hour a server it reaches, at most");
    }
}

#[test]
fn stops_everything_with_the_kill_switch() {
    let mut rollout = Rollout::new("1.4.0", 0);
    let moved = fleet(&rollout, 4);
    let canary = take_stage(&mut rollout, &moved);
    rollout.heard(&canary[0].server, "1.4.0", None);
    rollout.kill();
    assert_eq!(rollout.advance(&moved, 100), Err(RolloutError::Halted));
    assert_eq!(rollout.halted_because.as_deref(), Some("halted with `weft agents halt`"));
    assert_eq!(told(&rollout, &canary[0], "1.4.0", &moved, 100), Some(Instruction::GoBack));
    assert_eq!(told(&rollout, &canary[0], "1.3.0", &moved, 100), None, "back already");
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// A release every server goes back from never gets past the canary stage, whatever the order of claims,
    /// silences and attempts to advance, and however many teams they are; and only two servers ever try it.
    #[test]
    fn a_bad_release_never_passes_its_canary_stage(
        teams in 1u32..6,
        steps in prop::collection::vec((0u32..40, 0u8..3, 0u64..2_000), 0..200),
    ) {
        let mut rollout = Rollout::new("bad", 0);
        let moved = fleet_of(&rollout, 40, teams);
        for (n, action, now) in steps {
            let m = Moved { server: server(n), team: team(n % teams) };
            match action {
                0 if told(&rollout, &m, "1.3.0", &moved, now) == Some(Instruction::Take) => {
                    rollout.took((&m.server, &m.team), "1.3.0", now);
                }
                1 => rollout.heard(&m.server, "1.3.0", Some(("bad", "it did not start"))),
                _ => rollout.overdue(now, &all_along(now)),
            }
            rollout.settle(&moved, now);
            prop_assert_eq!(rollout.stage, Stage::Canary);
            prop_assert!(rollout.taken().len() <= 2, "{} servers tried it", rollout.taken().len());
        }
    }

    /// Whatever one team's servers say and do, in any order and at any time, no other team's server that runs the
    /// release is told to go back, and every one of theirs gets it.
    #[test]
    fn one_teams_servers_never_decide_for_anothers(
        steps in prop::collection::vec((0u32..4, 0u8..5, 0u64..900), 0..60),
    ) {
        let mut rollout = Rollout::new("1.4.0", 0);
        let moved = fleet_of(&rollout, 12, 3);
        let hostile = team(0);
        let others: Vec<&Moved> = moved.iter().filter(|m| m.team != hostile).collect();
        // Every other server asks for work, runs the release once it took it, and says so.
        let others_ask = |rollout: &mut Rollout, now: u64| {
            for m in &others {
                let runs = if rollout.taken().contains_key(&m.server) { "1.4.0" } else { "1.3.0" };
                assert_ne!(told(rollout, m, runs, &moved, now), Some(Instruction::GoBack), "{}", m.server);
                if told(rollout, m, runs, &moved, now) == Some(Instruction::Take) {
                    rollout.took((&m.server, &m.team), runs, now);
                    rollout.heard(&m.server, "1.4.0", None);
                    rollout.settle(&moved, now);
                }
            }
        };
        let mut now = 0;
        for (n, action, later) in steps {
            now += later;
            let s = server(n * 3);
            match action {
                0 | 1 if rollout.instruction((&s, &hostile), "0.0.1", &moved, now) == Some(Instruction::Take) => {
                    rollout.took((&s, &hostile), "0.0.1", now);
                }
                2 => rollout.heard(&s, "0.0.1", Some(("1.4.0", "no"))),
                3 => rollout.heard(&s, "1.4.0", None),
                _ => others_ask(&mut rollout, now),
            }
            rollout.overdue(now, &all_along(now));
            rollout.settle(&moved, now);
            prop_assert!(!rollout.halted);
        }
        // The hostile servers go on calling in and never take it: a stage waits an hour for them at most.
        for _ in 0..30 {
            now += 900;
            rollout.overdue(now, &all_along(now));
            rollout.settle(&moved, now);
            others_ask(&mut rollout, now);
        }
        prop_assert!(others.iter().all(|m| rollout.taken().contains_key(&m.server)), "{:?}", rollout.stage);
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
