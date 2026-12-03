use proptest::prelude::*;

use super::*;

const MODEL: &str = include_str!("../../../specs/tla/UptimeMC.cfg");

const MINUTE: u64 = CHECK_MINUTE_MS;

fn ok(minute: u64) -> Check {
    Check {
        minute: minute * MINUTE,
        at: Timestamp::from_millis(minute * MINUTE + 5),
        found: answered_with(200),
    }
}

fn answered_with(status: u16) -> Found {
    Found::Answered { status, took_ms: 12 }
}

fn fail(minute: u64) -> Check {
    Check {
        minute: minute * MINUTE,
        at: Timestamp::from_millis(minute * MINUTE + 5),
        found: answered_with(502),
    }
}

/// Every check applied in turn; the standing left and every change made.
fn run(checks: &[Check]) -> (Option<UptimeStanding>, Vec<UptimeChange>) {
    let mut standing: Option<UptimeStanding> = None;
    let mut changes = Vec::new();
    for check in checks {
        if let Some(applied) = UptimeStanding::apply(standing.as_ref(), check) {
            changes.extend(applied.change);
            standing = Some(applied.standing);
        }
    }
    (standing, changes)
}

#[test]
fn takes_down_after_from_the_model_it_was_checked_in() {
    let line =
        MODEL.lines().find(|line| line.trim().starts_with("DownAfter")).expect("DownAfter in UptimeMC.cfg");
    let value: u32 = line.split('=').nth(1).expect("a value").trim().parse().expect("a number");
    assert_eq!(value, DOWN_AFTER, "uptime.rs and UptimeMC.cfg disagree on DownAfter");
}

#[test]
fn stays_up_through_one_failed_check() {
    let (standing, changes) = run(&[ok(1), fail(2)]);
    let standing = standing.unwrap();
    assert_eq!(standing.status, UptimeStatus::Up);
    assert_eq!(standing.fails, 1);
    assert!(changes.is_empty());
}

#[test]
fn goes_down_once_after_two_failed_checks_in_a_row_since_the_first_of_them() {
    let (standing, changes) = run(&[ok(1), fail(2), fail(3), fail(4)]);
    let standing = standing.unwrap();
    assert_eq!(standing.status, UptimeStatus::Down);
    assert_eq!(standing.since, fail(2).at);
    assert_eq!(changes, vec![UptimeChange::Down { since: fail(2).at, at: fail(3).at, reason: "502".into() }]);
}

#[test]
fn comes_back_up_on_one_answer_and_says_how_long_it_was_down() {
    let (standing, changes) = run(&[ok(1), fail(2), fail(3), fail(4), ok(5)]);
    let standing = standing.unwrap();
    assert_eq!(standing.status, UptimeStatus::Up);
    assert_eq!(standing.since, ok(5).at);
    assert_eq!(standing.failing_since, None);
    assert_eq!(changes.len(), 2);
    assert_eq!(changes[1], UptimeChange::Up { at: ok(5).at, down_for: Duration::from_secs(180) });
}

#[test]
fn a_failure_between_answers_is_not_an_outage() {
    let (_, changes) = run(&[ok(1), fail(2), ok(3), fail(4), ok(5)]);
    assert!(changes.is_empty());
}

#[test]
fn a_late_answer_for_an_older_minute_changes_nothing() {
    let (down, _) = run(&[ok(1), fail(3), fail(4)]);
    assert_eq!(UptimeStanding::apply(down.as_ref(), &ok(2)), None);
    assert_eq!(UptimeStanding::apply(down.as_ref(), &ok(4)), None);
}

#[test]
fn a_first_check_that_fails_leaves_production_up_until_the_next_fails_too() {
    let (standing, changes) = run(&[fail(1)]);
    assert_eq!(standing.unwrap().status, UptimeStatus::Up);
    assert!(changes.is_empty());
    let (standing, _) = run(&[fail(1), fail(2)]);
    assert_eq!(standing.unwrap().since, fail(1).at);
}

#[test]
fn any_answer_under_500_is_up_and_no_answer_is_down() {
    for status in [200, 204, 301, 302, 401, 404, 499] {
        assert!(answered_with(status).is_up(), "{status}");
    }
    for status in [500, 502, 503, 504] {
        assert!(!answered_with(status).is_up(), "{status}");
    }
    let refused = Found::Failed { why: "connection refused".into(), took_ms: 3 };
    assert!(!refused.is_up());
    assert_eq!(refused.reason(), "connection refused");
    assert_eq!(answered_with(503).reason(), "503");
}

#[test]
fn a_check_is_for_the_minute_it_was_made_in() {
    assert_eq!(check_minute(Timestamp::from_millis(3 * MINUTE + 59_999)), 3 * MINUTE);
    assert_eq!(check_minute(Timestamp::from_millis(3 * MINUTE)), 3 * MINUTE);
}

#[test]
fn counts_the_checks_that_found_production_up() {
    assert_eq!(answered(&[ok(1), fail(2), ok(3)]), (2, 3));
    assert_eq!(answered(&[]), (0, 0));
}

#[test]
fn says_a_duration_in_whole_minutes() {
    assert_eq!(in_minutes(Duration::from_secs(20)), "1 minute");
    assert_eq!(in_minutes(Duration::from_secs(60)), "1 minute");
    assert_eq!(in_minutes(Duration::from_secs(150)), "2 minutes");
}

proptest! {
    /// The model's claims, over results arriving in any order with some lost: alerts alternate starting with down
    /// (`AlertsAlternate`), and the standing follows the newest results applied (`FollowsTheNewest`).
    #[test]
    fn follows_the_newest_checks_and_tells_each_change_once(
        results in proptest::collection::vec((1u64..30, any::<bool>()), 0..40),
    ) {
        let checks: Vec<Check> = results.iter().map(|&(minute, up)| if up { ok(minute) } else { fail(minute) }).collect();
        let mut standing: Option<UptimeStanding> = None;
        let mut applied: Vec<&Check> = Vec::new();
        let mut changes = Vec::new();
        for check in &checks {
            if let Some(next) = UptimeStanding::apply(standing.as_ref(), check) {
                applied.push(check);
                changes.extend(next.change);
                standing = Some(next.standing);
            }
        }
        for (index, change) in changes.iter().enumerate() {
            let down = matches!(change, UptimeChange::Down { .. });
            prop_assert_eq!(down, index % 2 == 0, "alerts alternate, starting with down: {:?}", changes);
        }
        prop_assert!(applied.windows(2).all(|pair| pair[0].minute < pair[1].minute), "applied by minute");
        let Some(standing) = standing else { return Ok(()) };
        let newest: Vec<&&Check> = applied.iter().rev().take(DOWN_AFTER as usize).collect();
        let all_failed = newest.len() == DOWN_AFTER as usize && newest.iter().all(|check| !check.found.is_up());
        match standing.status {
            UptimeStatus::Down => prop_assert!(!newest[0].found.is_up(), "down, yet the newest check answered"),
            UptimeStatus::Up => prop_assert!(!all_failed, "up, yet the newest checks all failed"),
        }
        prop_assert_eq!(standing.last_minute, applied.last().map_or(0, |check| check.minute));
    }
}
