use super::*;
use crate::ids::TeamId;
use crate::rollout::{Instruction, Moved, QUIET_SECONDS, Stage, TAKE_WITHIN_SECONDS};

const WHY: &str = "https://releases.example/v1.4.0/SHA256SUMS answered 503";

fn moved() -> Vec<Moved> {
    // Two teams' servers, the operator's first.
    let team = |n: u32| if n < 2 { TeamId::first() } else { TeamId::parse("team_other").unwrap() };
    let server = |n: u32| ServerId::parse(&format!("srv_{n}")).unwrap();
    (0..4).map(|n| Moved { server: server(n), team: team(n) }).collect()
}

/// A rollout whose canary, the first of `moved`, was told to take the release at `at`.
fn told(moved: &[Moved], at: u64) -> Rollout {
    let mut rollout = Rollout::new("1.4.0", 0);
    take(&mut rollout, &moved[0], at);
    rollout
}

fn take(rollout: &mut Rollout, m: &Moved, at: u64) {
    rollout.took((&m.server, &m.team), "1.3.0", at);
}

fn instruction(rollout: &Rollout, m: &Moved, moved: &[Moved], now: u64) -> Option<Instruction> {
    rollout.instruction((&m.server, &m.team), "1.3.0", moved, now)
}

#[test]
fn a_release_that_could_not_be_fetched_is_held_against_nobody_and_offered_again() {
    let moved = moved();
    let mut rollout = told(&moved, 100);
    assert!(rollout.unfetched(&moved[0].server, "1.4.0", WHY));
    rollout.overdue(100 + 10 * TAKE_WITHIN_SECONDS, 0);
    rollout.settle(&moved, 200);
    assert!(!rollout.halted && rollout.held_back().is_empty());
    assert_eq!(rollout.stage, Stage::Canary, "nor has it been tried");
    let taken = &rollout.taken()[&moved[0].server];
    assert_eq!(taken.health, Some(Health::Unfetched));
    assert!(taken.detail.as_deref().is_some_and(|said| said.ends_with(WHY)), "{taken:?}");
    assert_eq!(instruction(&rollout, &moved[0], &moved, 200), Some(Instruction::Take), "once it asks");
    assert_eq!(instruction(&rollout, &moved[1], &moved, 200), None, "the canary goes first all the same");
    // Told again, it is as if for the first time: silent for ten minutes, it counts as any other.
    take(&mut rollout, &moved[0], 5_000);
    let taken = &rollout.taken()[&moved[0].server];
    assert_eq!((taken.at, taken.health, taken.detail.as_deref()), (5_000, None, None));
    rollout.overdue(5_000 + TAKE_WITHIN_SECONDS - 1, 0);
    assert!(rollout.held_back().is_empty());
    rollout.overdue(5_000 + TAKE_WITHIN_SECONDS, 0);
    assert_eq!(rollout.held_back().len(), 1);
}

#[test]
fn a_server_that_gets_it_in_the_end_runs_it_or_does_not_as_any_other() {
    let moved = moved();
    let mut rollout = told(&moved, 100);
    rollout.unfetched(&moved[0].server, "1.4.0", WHY);
    take(&mut rollout, &moved[0], 200);
    let mut fails = rollout.clone();
    rollout.heard(&moved[0].server, "1.4.0", None);
    assert!(rollout.unfetched(&moved[0].server, "1.4.0", WHY), "late word of an earlier try");
    assert_eq!(rollout.taken()[&moved[0].server].health, Some(Health::Healthy), "it runs it");
    rollout.settle(&moved, 200);
    assert_eq!(rollout.stage, Stage::All, "the canary is the early stage of four");
    fails.heard(&moved[0].server, "1.3.0", Some(("1.4.0", "it did not start")));
    assert_eq!(fails.held_back().len(), 1);
    assert!(!fails.unfetched(&moved[0].server, "1.3.9", WHY), "of a release before this one");
}

/// Somebody installs the release there by hand meanwhile: it runs it, however it came.
#[test]
fn a_server_that_runs_it_all_the_same_is_healthy() {
    let moved = moved();
    let mut rollout = told(&moved, 100);
    rollout.unfetched(&moved[0].server, "1.4.0", WHY);
    rollout.heard(&moved[0].server, "1.4.0", None);
    assert_eq!(rollout.taken()[&moved[0].server].health, Some(Health::Healthy));
}

/// A server that can never reach the releases' host keeps the release from nobody else: an hour after it was first
/// told, however often it has asked since, another takes its place.
#[test]
fn a_server_that_never_gets_it_holds_a_stage_for_an_hour_and_no_longer() {
    let moved = moved();
    let mut rollout = told(&moved, 100);
    for at in [100, 1_900, 3_700] {
        take(&mut rollout, &moved[0], at);
        rollout.unfetched(&moved[0].server, "1.4.0", WHY);
        rollout.settle(&moved, at);
    }
    assert_eq!(rollout.stage, Stage::Canary);
    assert_eq!(instruction(&rollout, &moved[2], &moved, QUIET_SECONDS - 1), None);
    assert_eq!(instruction(&rollout, &moved[2], &moved, QUIET_SECONDS), Some(Instruction::Take));
    take(&mut rollout, &moved[2], QUIET_SECONDS);
    rollout.heard(&moved[2].server, "1.4.0", None);
    rollout.settle(&moved, 2 * QUIET_SECONDS);
    assert_eq!(rollout.stage, Stage::All, "one that runs it stands in for the one that has not tried it");
}
