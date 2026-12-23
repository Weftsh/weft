//! The hour a stage's servers run the release before more do.

use super::*;

/// The servers told to take the release at `now`, though none does.
fn offered(rollout: &Rollout, moved: &[Moved], now: u64) -> usize {
    moved.iter().filter(|m| told(rollout, m, "1.3.0", moved, now) == Some(Instruction::Take)).count()
}

/// One server of each of `teams` takes the release at `now` and goes back from it.
fn go_back(rollout: &mut Rollout, teams: std::ops::Range<u32>, now: u64) {
    for n in teams {
        let (s, t) = (server(1_000 + n), team(n));
        rollout.took((&s, &t), "1.3.0", now);
        rollout.heard(&s, "1.3.0", Some(("1.4.0", "it did not start")), now);
        rollout.settle(&[], now);
    }
}

#[test]
fn twenty_servers_take_it_one_then_one_then_the_rest_an_hour_apart() {
    let mut rollout = Rollout::new("1.4.0", 0);
    let moved = fleet(&rollout, 20);
    let mut now = 100;
    assert_eq!(take_at(&mut rollout, &moved, now).len(), 1);
    // It is slow to call in: its hour counts from then, and not from when it took the release.
    now += 300;
    let canary = rollout.taken().keys().next().unwrap().clone();
    rollout.heard(&canary, "1.4.0", None, now);
    for (next, stage) in [(1, Stage::Early), (18, Stage::All)] {
        rollout.settle(&moved, now + 59 * 60);
        assert_eq!(offered(&rollout, &moved, now + 59 * 60), 0, "before {stage:?}");
        rollout.settle(&moved, now + SOAK_SECONDS - 1);
        assert_eq!(offered(&rollout, &moved, now + SOAK_SECONDS - 1), 0, "before {stage:?}");
        now += SOAK_SECONDS;
        rollout.settle(&moved, now);
        assert_eq!(rollout.stage, stage);
        assert_eq!(take_and_run(&mut rollout, &moved, now).len(), next);
    }
}

#[test]
fn of_four_servers_the_other_three_take_it_an_hour_after_the_first() {
    let mut rollout = Rollout::new("1.4.0", 0);
    let moved = fleet(&rollout, 4);
    take_and_run(&mut rollout, &moved, 100);
    rollout.settle(&moved, 100 + SOAK_SECONDS - 1);
    assert_eq!(offered(&rollout, &moved, 100 + SOAK_SECONDS - 1), 0);
    rollout.settle(&moved, 100 + SOAK_SECONDS);
    assert_eq!(offered(&rollout, &moved, 100 + SOAK_SECONDS), 3);
}

#[test]
fn says_what_the_stage_waits_for_and_for_how_long() {
    let mut rollout = Rollout::new("1.4.0", 0);
    let moved = fleet(&rollout, 250);
    let canary = take_stage(&mut rollout, &moved);
    let says = |rollout: &Rollout, now: u64| rollout.clone().advance(&moved, now).unwrap_err().to_string();
    let not_yet = "3 server(s) in this stage do not run the release yet, and it moves on an hour after the last of \
                   them does";
    assert_eq!(says(&rollout, 100), not_yet);
    for (n, m) in canary.iter().enumerate() {
        rollout.heard(&m.server, "1.4.0", None, 100 + 60 * u64::try_from(n).unwrap());
    }
    let hour = |n: u32, left: &str| {
        format!(
            "{n} server(s) in this stage have not run the release for an hour yet: it moves on in {left} at the earliest"
        )
    };
    let last = 100 + 120;
    assert_eq!(says(&rollout, last + 18 * 60), hour(3, "42 minutes"));
    assert_eq!(says(&rollout, last + 58 * 60), hour(2, "2 minutes"), "the first has");
    assert_eq!(says(&rollout, last + SOAK_SECONDS - 1), hour(1, "1 minute"));
}

/// A server calls in after it took the release, so an hour without a take is over before its own hour is.
#[test]
fn nobody_beyond_the_stage_takes_it_while_a_server_is_in_its_hour_however_long_ago_the_last_took_it() {
    let mut rollout = Rollout::new("1.4.0", 0);
    let moved = fleet(&rollout, 20);
    let canary = take_stage(&mut rollout, &moved);
    let called = 100 + TAKE_WITHIN_SECONDS - 1;
    rollout.heard(&canary[0].server, "1.4.0", None, called);
    for now in [100 + QUIET_SECONDS, called + SOAK_SECONDS - 1] {
        rollout.settle(&moved, now);
        assert_eq!((rollout.stage, offered(&rollout, &moved, now)), (Stage::Canary, 0));
    }
    // Early is one server more, and not whoever asks.
    rollout.settle(&moved, called + SOAK_SECONDS);
    assert_eq!(offered(&rollout, &moved, called + SOAK_SECONDS), 1);
}

#[test]
fn servers_of_several_teams_that_go_back_as_the_last_stage_begins_halt_it_for_everyone() {
    let mut rollout = Rollout::new("1.4.0", 0);
    let moved = fleet_of(&rollout, 20, 4);
    let now = to_the_last_stage(&mut rollout, &moved);
    go_back(&mut rollout, 10..15, now);
    assert_eq!((rollout.finished_at, rollout.halted), (None, true));
}

/// No control plane was there for hours: the last stage begins in a quiet hour. So it does where others stand in for a
/// server that never asks.
#[test]
fn a_last_stage_that_begins_in_a_quiet_hour_does_not_finish_the_rollout() {
    let mut rollout = Rollout::new("1.4.0", 0);
    let moved = fleet(&rollout, 4);
    take_and_run(&mut rollout, &moved, 100);
    let back = 100 + 5 * QUIET_SECONDS;
    rollout.settle(&moved, back);
    assert_eq!((rollout.stage, rollout.stage_at), (Stage::All, Some(back)));
    let mut later = rollout.clone();
    go_back(&mut rollout, 10..15, back + QUIET_SECONDS - 1);
    assert_eq!((rollout.finished_at, rollout.halted), (None, true));
    go_back(&mut later, 10..15, back + QUIET_SECONDS);
    assert_eq!((later.finished_at, later.halted), (Some(back + QUIET_SECONDS), false), "an hour in, it has");
}

/// After the control planes were away: it is overdue before long, or calls in and has its hour.
#[test]
fn a_rollout_has_not_finished_while_a_server_has_yet_to_say_how_it_went() {
    let mut rollout = Rollout::new("1.4.0", 0);
    let moved = fleet(&rollout, 4);
    let now = to_the_last_stage(&mut rollout, &moved);
    take_at(&mut rollout, &moved, now);
    let back = now + 5 * QUIET_SECONDS;
    rollout.took((&server(900), &team(0)), "1.3.0", back);
    assert_eq!(rollout.finished_at, None);
}

#[test]
fn going_back_never_waits_for_the_hour() {
    let mut rollout = Rollout::new("1.4.0", 0);
    let moved = fleet_of(&rollout, 250, 1);
    let canary = take_and_run(&mut rollout, &moved, 100);
    let now = 100 + SOAK_SECONDS / 2;
    let mut held_back = rollout.clone();
    rollout.kill();
    assert_eq!(told(&rollout, &canary[0], "1.4.0", &moved, now), Some(Instruction::GoBack));
    held_back.took((&server(900), &team(0)), "1.3.0", now);
    held_back.heard(&server(900), "1.3.0", Some(("1.4.0", "it did not start")), now);
    held_back.settle(&moved, now);
    assert_eq!(told(&held_back, &canary[0], "1.4.0", &moved, now), Some(Instruction::GoBack));
}

/// What a control plane from before the hour was kept wrote, or left there from the rollout before.
#[test]
fn a_healthy_server_with_no_time_of_this_rollout_counts_from_when_it_took_it() {
    for healthy_at in [None, Some(40)] {
        let mut began = Rollout::new("1.4.0", 50);
        let moved = fleet(&began, 4);
        take_and_run(&mut began, &moved, 100);
        let mut taken = began.taken().clone();
        for t in taken.values_mut() {
            t.healthy_at = healthy_at;
        }
        let mut rollout = Rollout::from_parts("1.4.0".into(), Stage::Canary, false, None, 50, None, taken);
        assert!(rollout.advance(&moved, 100 + SOAK_SECONDS - 1).is_err());
        assert_eq!(rollout.advance(&moved, 100 + SOAK_SECONDS), Ok(Stage::Early));
    }
}
