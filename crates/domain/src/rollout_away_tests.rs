use super::*;
use crate::ids::TeamId;
use crate::rollout::{Instruction, Stage};

const TOOK_AT: u64 = 1_000;

fn server(n: u32) -> ServerId {
    ServerId::parse(&format!("srv_{n}")).unwrap()
}

/// One team's rollout in which three servers took the release at `TOOK_AT`, and the first runs it well.
fn rollout() -> Rollout {
    let mut rollout = Rollout::new("1.4.0", 0);
    for n in 0..3 {
        rollout.took((&server(n), &TeamId::first()), "1.3.0", TOOK_AT);
    }
    rollout.heard(&server(0), "1.4.0", None, TOOK_AT);
    rollout
}

fn unhealthy(rollout: &Rollout) -> usize {
    rollout.taken().values().filter(|t| t.health == Some(Health::Unhealthy)).count()
}

#[test]
fn the_calls_begin_again_after_a_gap_longer_than_servers_leave_between_them() {
    let mut listening = Listening::default();
    assert_eq!(listening.since(500), 500, "nobody has called yet");
    assert_eq!(listening.heard(1_000), 1_000);
    assert_eq!(listening.heard(1_000 + LISTENING_GAP_SECONDS), 1_000);
    assert_eq!(listening.heard(1_030), 1_000, "a clock put back is no gap");
    let after = 1_001 + 2 * LISTENING_GAP_SECONDS;
    assert_eq!((listening.since(after), listening.heard(after)), (after, after));
    assert_eq!(listening.since(after + 1), after);
}

#[test]
fn counts_a_servers_silence_only_while_there_was_a_control_plane_to_call() {
    let mut rollout = rollout();
    // The control plane went away as the servers took the release, and is back eleven minutes later.
    let back = TOOK_AT + 660;
    let mut listening = Listening::default();
    rollout.overdue(back, &listening);
    for at in (back..back + TAKE_WITHIN_SECONDS).step_by(30) {
        listening.heard(at);
        rollout.overdue(at, &listening);
    }
    assert_eq!(unhealthy(&rollout), 0, "they had nobody to call");
    rollout.overdue(back + TAKE_WITHIN_SECONDS, &listening);
    assert_eq!(unhealthy(&rollout), 2, "ten minutes of a control plane that hears the others");
}

/// The team's one other server builds for minutes at a time, and calls between: no ten minutes of calls ever pass, and
/// the release went to the next server though nobody had come back on it.
#[test]
fn counts_a_servers_silence_in_the_end_though_few_others_call() {
    let mut rollout = rollout();
    let mut listening = Listening::default();
    let silent = TOOK_AT + 3 * TAKE_WITHIN_SECONDS;
    for at in (TOOK_AT..silent).step_by(180) {
        listening.heard(at);
        rollout.overdue(at, &listening);
    }
    assert_eq!(unhealthy(&rollout), 0, "not yet");
    listening.heard(silent);
    rollout.overdue(silent, &listening);
    assert_eq!(unhealthy(&rollout), 2);
}

#[test]
fn a_server_that_went_back_as_the_control_plane_was_away_is_offered_the_release_once_more() {
    let mut rollout = rollout();
    let (back, s) = (TOOK_AT + 360, server(1));
    assert!(
        !rollout.excuse(&s, "1.4.0", back, TOOK_AT - 1),
        "a control plane that was there hears it as before"
    );
    assert!(!rollout.excuse(&s, "1.2.0", back, back), "another release than this one");
    assert!(!rollout.excuse(&server(0), "1.4.0", back, back), "one that ran it");
    assert!(rollout.excuse(&s, "1.4.0", back, back));
    let told = rollout.instruction((&s, &TeamId::first()), "1.3.0", &[], back);
    assert_eq!((told, unhealthy(&rollout)), (Some(Instruction::Take), 0));
    assert!(rollout.excuse(&s, "1.4.0", back + 1, back), "said again, as the answer was lost");
    assert_eq!(rollout.taken()[&s].at, back, "its ten minutes start over once");
    // Its trial again, on a control plane whose one server it is: nobody else says whether that was there.
    let again = back + TRIAL_SECONDS + 30;
    assert!(
        !rollout.excuse(&s, "1.4.0", again, again),
        "once, or a release that cannot call in is tried for ever"
    );
    rollout.heard(&s, "1.4.0", None, again);
    assert_eq!(rollout.taken()[&s].detail, None);
}

#[test]
fn a_stopped_release_is_offered_to_nobody_again() {
    let mut halted = rollout();
    halted.kill();
    assert!(!halted.excuse(&server(1), "1.4.0", 2_000, 2_000));
    let mut held_back = rollout();
    held_back.heard(&server(2), "1.3.0", Some(("1.4.0", "it did not start")), 2_000);
    assert!(!held_back.excuse(&server(1), "1.4.0", 2_000, 2_000));
    assert_eq!(held_back.stage, Stage::Canary);
}
