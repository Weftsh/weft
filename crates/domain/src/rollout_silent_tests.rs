//! A server that says a release broke its apps.

use super::*;

/// `m`, which runs the release, says at `now` that `apps` of its stopped answering, and the control plane takes it in.
fn says(rollout: &mut Rollout, m: &Moved, apps: usize, moved: &[Moved], now: u64) {
    rollout.silent(&m.server, "1.4.0", ("1.4.0", apps), now);
    rollout.settle(moved, now);
}

/// A rollout that finished before one more server took the release at the time given, and has just called in on it.
fn finished_before_a_late_one() -> (Rollout, Vec<Moved>, Moved, u64) {
    let mut rollout = Rollout::new("1.4.0", 0);
    let moved = fleet_of(&rollout, 6, 2);
    let last_stage = to_the_last_stage(&mut rollout, &moved);
    take_and_run(&mut rollout, &moved, last_stage);
    let late = Moved { server: server(900), team: team(0) };
    let now = last_stage + SOAK_SECONDS + QUIET_SECONDS;
    rollout.took((&late.server, &late.team), "1.2.0", now);
    assert_eq!(rollout.finished_at, Some(now));
    (rollout, moved, late, now)
}

#[test]
fn sends_its_teams_servers_back_and_the_others_go_on() {
    let mut rollout = Rollout::new("1.4.0", 0);
    let moved = fleet_of(&rollout, 250, 3);
    let canary = take_and_run(&mut rollout, &moved, 100);
    let now = 100 + SOAK_SECONDS - 1;
    says(&mut rollout, &canary[0], 2, &moved, now);
    let taken = &rollout.taken()[&canary[0].server];
    assert_eq!(taken.health, Some(Health::Unhealthy));
    let said = "runs 1.4.0, but 2 app(s) that answered before it no longer do";
    assert_eq!(taken.detail.as_deref(), Some(said));
    for m in &moved {
        let took = rollout.taken().contains_key(&m.server);
        let theirs = m.team == canary[0].team;
        let back = (took && theirs).then_some(Instruction::GoBack);
        assert_eq!(told(&rollout, m, "1.4.0", &moved, now), back, "{}", m.server);
        if theirs {
            assert_eq!(told(&rollout, m, "1.3.0", &moved, now), None, "nor is it offered it again");
        }
    }
    assert!(!rollout.halted);
    assert!(!take_at(&mut rollout, &moved, now).is_empty(), "others stand in for the canary's team");
}

#[test]
fn halts_it_for_everyone_once_servers_of_several_teams_do() {
    let mut rollout = Rollout::new("1.4.0", 0);
    let moved = fleet_of(&rollout, 20, 4);
    let first = take_and_run(&mut rollout, &moved, 100);
    says(&mut rollout, &first[0], 1, &moved, 200);
    let second = take_and_run(&mut rollout, &moved, 200);
    assert_ne!(first[0].team, second[0].team);
    assert!(!rollout.halted);
    says(&mut rollout, &second[0], 1, &moved, 300);
    let why = format!("{} runs 1.4.0, but 1 app(s) that answered before it no longer do", first[0].server);
    assert_eq!(rollout.halted_because, Some(why));
}

#[test]
fn in_a_finished_rollout_goes_back_alone_until_it_runs_the_release_before() {
    let (mut rollout, moved, late, now) = finished_before_a_late_one();
    rollout.heard(&late.server, "1.4.0", None, now + 5);
    says(&mut rollout, &late, 1, &[], now + 10);
    for later in [now + 10, now + 20 * SOAK_SECONDS] {
        assert_eq!(told(&rollout, &late, "1.4.0", &[], later), Some(Instruction::GoBack));
        assert_eq!(told(&rollout, &late, "1.2.0", &[], later), None, "nor is it offered it again");
        for m in moved.iter().chain([&Moved { server: server(901), team: team(0) }]) {
            assert_eq!(told(&rollout, m, "1.4.0", &[], later), None, "{}", m.server);
        }
    }
    assert_eq!((rollout.halted, rollout.held_back().len()), (false, 0));
}

/// It counts as unhealthy too, and its apps may well answer: it has no first call on the release.
#[test]
fn a_late_server_that_was_only_quiet_is_told_nothing_when_it_calls() {
    let (mut rollout, _, late, now) = finished_before_a_late_one();
    let calls = now + TAKE_WITHIN_SECONDS;
    rollout.overdue(calls, &all_along(calls));
    rollout.heard(&late.server, "1.4.0", None, calls);
    says(&mut rollout, &late, 1, &[], calls);
    assert_eq!(rollout.taken()[&late.server].health, Some(Health::Unhealthy));
    assert_eq!(told(&rollout, &late, "1.4.0", &[], calls), None);
}

#[test]
fn counts_only_of_the_release_it_runs_and_took_within_its_hour() {
    let mut rollout = Rollout::new("1.4.0", 0);
    let moved = fleet(&rollout, 4);
    let canary = take_and_run(&mut rollout, &moved, 100).remove(0).server;
    let other = moved.iter().map(|m| &m.server).find(|s| **s != canary).unwrap();
    let over = 100 + SOAK_SECONDS;
    for (server, runs, said, now, why) in [
        (&canary, "1.4.0", ("1.3.0", 1), 200, "names another release"),
        (&canary, "1.3.0", ("1.4.0", 1), 200, "runs another release"),
        (other, "1.4.0", ("1.4.0", 1), 200, "did not take it"),
        (&canary, "1.4.0", ("1.4.0", 1), over, "says it after its hour"),
        (&canary, "1.4.0", ("1.4.0", 0), 200, "names no project"),
    ] {
        let before = rollout.clone();
        rollout.silent(server, runs, said, now);
        assert_eq!(rollout, before, "a server that {why}");
    }
    rollout.silent(&canary, "1.4.0", ("1.4.0", 1), over - 1);
    let before = rollout.clone();
    rollout.silent(&canary, "1.4.0", ("1.4.0", 5), over - 1);
    assert_eq!(rollout, before, "a server that is unhealthy already");
    assert_eq!(rollout.held_back().len(), 1);
}

/// What a control plane from before the first call was kept left there.
#[test]
fn a_late_server_with_no_first_call_kept_goes_back_within_an_hour_of_taking_it() {
    let (rollout, _, late, now) = finished_before_a_late_one();
    let mut taken = rollout.taken().clone();
    taken.get_mut(&late.server).unwrap().health = Some(Health::Healthy);
    let mut kept = Rollout::from_parts("1.4.0".into(), Stage::All, false, None, 0, Some(now), taken);
    let mut after = kept.clone();
    says(&mut after, &late, 1, &[], now + SOAK_SECONDS);
    assert_eq!(after, kept);
    says(&mut kept, &late, 1, &[], now + SOAK_SECONDS - 1);
    assert_eq!(told(&kept, &late, "1.4.0", &[], now + SOAK_SECONDS), Some(Instruction::GoBack));
}

/// The rollout finished an hour after every other server's own was over, so a clock that says otherwise is behind.
#[test]
fn a_clock_that_is_behind_sends_nobody_back_from_a_finished_rollout() {
    let (mut rollout, moved, _, _) = finished_before_a_late_one();
    let before = rollout.clone();
    for m in &moved {
        says(&mut rollout, m, 1, &[], 200);
    }
    assert_eq!(rollout, before);
}

/// The quiet hour, after which the rollout has finished, begins as the last server's own ends, whatever it said in it.
#[test]
fn a_server_that_says_so_late_in_its_hour_does_not_finish_the_rollout() {
    let mut rollout = Rollout::new("1.4.0", 0);
    let moved = fleet_of(&rollout, 6, 2);
    let last_stage = to_the_last_stage(&mut rollout, &moved);
    take_and_run(&mut rollout, &moved, last_stage);
    let last = Moved { server: server(800), team: team(0) };
    let (took, called) = (last_stage + 1_000, last_stage + 1_300);
    rollout.took((&last.server, &last.team), "1.3.0", took);
    rollout.heard(&last.server, "1.4.0", None, called);
    let end = called + SOAK_SECONDS;
    says(&mut rollout, &last, 1, &moved, end - 1);
    let took_at = |now: u64| {
        let mut rollout = rollout.clone();
        rollout.took((&server(900), &team(7)), "1.3.0", now);
        rollout.finished_at
    };
    assert_eq!(took_at(end + QUIET_SECONDS - 1), None);
    assert_eq!(took_at(end + QUIET_SECONDS), Some(end + QUIET_SECONDS));
}
