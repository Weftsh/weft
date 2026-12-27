use std::collections::BTreeSet;

use super::*;
use crate::placement::ServerLabel;

const SPEC: &str = include_str!("../../../specs/tla/Moves.tla");

fn between<'a>(text: &'a str, start: &str, end: &str) -> &'a str {
    let from = text.find(start).unwrap() + start.len();
    let to = text[from..].find(end).unwrap() + from;
    &text[from..to]
}

fn server(id: &str) -> ServerId {
    ServerId::parse(id).unwrap()
}

fn a_move(phase: MovePhase) -> Move {
    Move {
        id: MoveId::parse("mov_1").unwrap(),
        team: TeamId::first(),
        project: ProjectId::parse("shop").unwrap(),
        environment: EnvTarget::Production,
        from: server("srv_1"),
        to: server("srv_2"),
        memory_mb: 512,
        phase,
        cause: MoveCause::Drain,
        booked_at: Timestamp::from_millis(0),
        changed_at: Timestamp::from_millis(0),
        names_at: None,
        led_at: None,
        why: None,
    }
}

fn capacity(id: &str, reserved: u64) -> ServerCapacity {
    ServerCapacity {
        id: server(id),
        labels: ServerLabel::every(),
        online: true,
        memory_total_mb: 1024,
        memory_reserved_mb: reserved,
        takes_memory: false,
    }
}

#[test]
fn the_rust_table_equals_the_tla_model() {
    let spec: BTreeSet<(String, String, String)> =
        between(SPEC, "\\* BEGIN TRANSITIONS", "\\* END TRANSITIONS")
            .split("<<")
            .skip(1)
            .map(|chunk| {
                let parts: Vec<String> = chunk
                    .split(">>")
                    .next()
                    .unwrap()
                    .split(',')
                    .map(|p| p.trim().trim_matches('"').to_owned())
                    .collect();
                (parts[0].clone(), parts[1].clone(), parts[2].clone())
            })
            .collect();
    let code: BTreeSet<(String, String, String)> = TRANSITIONS
        .iter()
        .map(|(f, e, t)| (f.as_str().to_owned(), e.as_str().to_owned(), t.as_str().to_owned()))
        .collect();
    assert_eq!(code.len(), TRANSITIONS.len(), "the Rust table repeats an entry");
    assert_eq!(code, spec, "moves.rs and Moves.tla disagree");
}

#[test]
fn the_rust_phases_equal_the_tla_model() {
    let spec: BTreeSet<String> =
        between(SPEC, "Phases == {", "}").split(',').map(|s| s.trim().trim_matches('"').to_owned()).collect();
    let code: BTreeSet<String> = MovePhase::ALL.iter().map(|p| p.as_str().to_owned()).collect();
    assert_eq!(code, spec);
}

#[test]
fn every_event_leads_one_way_from_where_it_starts() {
    for (i, (from, event, _)) in TRANSITIONS.iter().enumerate() {
        let again = TRANSITIONS.iter().skip(i + 1).any(|(f, e, _)| f == from && e == event);
        assert!(!again, "{from:?} on {event:?} leads two ways");
    }
}

#[test]
fn a_move_switches_only_once_staged_and_is_cancelled_only_before_the_switch() {
    assert_eq!(MovePhase::Staged.after(MoveEvent::Switch), Some(MovePhase::Switched));
    assert_eq!(MovePhase::Booked.after(MoveEvent::Switch), None);
    assert_eq!(MovePhase::Cancelled.after(MoveEvent::Switch), None);
    assert_eq!(MovePhase::Booked.after(MoveEvent::Cancel), Some(MovePhase::Cancelled));
    assert_eq!(MovePhase::Switched.after(MoveEvent::Cancel), None);
    assert_eq!(MovePhase::Started.after(MoveEvent::Cancel), None);
}

#[test]
fn only_a_failure_ends_a_move_that_has_switched_and_it_ends_cancelled() {
    for phase in [MovePhase::Switched, MovePhase::Started] {
        assert_eq!(phase.after(MoveEvent::Fail), Some(MovePhase::Cancelled), "{phase:?}");
    }
    for phase in
        [MovePhase::None, MovePhase::Booked, MovePhase::Staged, MovePhase::Done, MovePhase::Cancelled]
    {
        assert_eq!(phase.after(MoveEvent::Fail), None, "{phase:?}");
    }
    assert!(!MovePhase::Cancelled.in_flight() && !MovePhase::Cancelled.holds_room());
}

#[test]
fn phases_and_causes_read_back_as_written() {
    for phase in MovePhase::ALL {
        assert_eq!(MovePhase::parse(phase.as_str()), Some(phase));
    }
    for cause in [MoveCause::Drain, MoveCause::Autoscaler, MoveCause::Memory] {
        assert_eq!(MoveCause::parse(cause.as_str()), Some(cause));
    }
    assert_eq!(MovePhase::parse("moving"), None);
}

/// `BookForMemory` in `specs/tla/AppMemory.tla` books what the app does not have; the others what it has.
#[test]
fn a_move_for_memory_holds_more_than_is_set_aside_and_only_where_the_agent_takes_figures() {
    let holds = |cause, memory_mb, set_aside, takes_memory| {
        Move { cause, memory_mb, ..a_move(MovePhase::Booked) }.holds_what_it_needs(set_aside, takes_memory)
    };
    for (memory_mb, more) in [(1023, false), (1024, false), (1025, true), (2048, true)] {
        assert_eq!(holds(MoveCause::Memory, memory_mb, 1024, true), more, "{memory_mb}");
        assert!(!holds(MoveCause::Memory, memory_mb, 1024, false), "{memory_mb}: held to 512 there");
    }
    assert!(!holds(MoveCause::Memory, 512, 128, false), "what that agent holds any app to is no figure");
    for cause in [MoveCause::Drain, MoveCause::Autoscaler] {
        assert!(holds(cause, 1024, 1024, true) && !holds(cause, 1025, 1024, true), "{cause:?}");
        assert!(holds(cause, 512, 128, false), "{cause:?}");
        assert_eq!(holds(cause, 512, 1024, false), cause == MoveCause::Drain, "{cause:?}");
    }
}

#[test]
fn a_booking_holds_room_on_its_target_until_the_switch() {
    let servers = vec![capacity("srv_1", 512), capacity("srv_2", 0)];
    for phase in [MovePhase::Booked, MovePhase::Staged] {
        let held = with_bookings(servers.clone(), &[a_move(phase)]);
        assert_eq!(held[1].memory_reserved_mb, 512, "{phase:?}");
        assert_eq!(held[0].memory_reserved_mb, 512, "{phase:?}: the app is still placed where it was");
    }
    for phase in [MovePhase::Switched, MovePhase::Started, MovePhase::Done, MovePhase::Cancelled] {
        let held = with_bookings(servers.clone(), &[a_move(phase)]);
        assert_eq!(held[1].memory_reserved_mb, 0, "{phase:?}: the placement holds it now, or nothing does");
    }
}

#[test]
fn a_server_takes_one_move_at_a_time_either_way() {
    let moving = [a_move(MovePhase::Switched)];
    assert!(busy(&server("srv_1"), &moving));
    assert!(busy(&server("srv_2"), &moving));
    assert!(!busy(&server("srv_3"), &moving));
    assert!(!busy(&server("srv_1"), &[a_move(MovePhase::Started)]), "it runs on srv_2: srv_1 only forwards");
    assert!(!busy(&server("srv_2"), &[a_move(MovePhase::Started)]));
    assert!(!busy(&server("srv_1"), &[a_move(MovePhase::Done)]));
    assert!(!busy(&server("srv_2"), &[a_move(MovePhase::Cancelled)]));
}

#[test]
fn the_window_runs_from_when_the_names_point_at_the_target() {
    let mut started = a_move(MovePhase::Started);
    assert!(!started.window_over(Timestamp::from_millis(3_600_000)), "the names never moved");
    started.names_at = Some(Timestamp::from_millis(60_000));
    started.led_at = Some(Timestamp::from_millis(60_000));
    assert!(!started.window_over(Timestamp::from_millis(60_000 + 599_999)));
    assert!(started.window_over(Timestamp::from_millis(60_000 + 600_000)));
    let mut switched = started;
    switched.phase = MovePhase::Switched;
    assert!(!switched.window_over(Timestamp::from_millis(3_600_000)), "not running on the target yet");
}

/// It runs from the later of the two, whichever that is, and never while visitors are not led there.
#[test]
fn the_window_runs_from_when_visitors_are_led_to_the_target_too() {
    let at = |ms| Some(Timestamp::from_millis(ms));
    let over = |names_at, led_at, now| {
        Move { names_at, led_at, ..a_move(MovePhase::Started) }.window_over(Timestamp::from_millis(now))
    };
    assert!(!over(at(0), None, 24 * 3_600_000), "nobody is led there");
    assert!(!over(None, at(0), 24 * 3_600_000), "the names never moved");
    for (names_at, led_at) in [(at(0), at(60_000)), (at(60_000), at(0))] {
        assert!(!over(names_at, led_at, 60_000 + 599_999));
        assert!(over(names_at, led_at, 60_000 + 600_000));
    }
}

#[test]
fn a_move_that_never_switches_is_overdue_after_the_deadline() {
    let booked = a_move(MovePhase::Booked);
    assert!(!booked.overdue(Timestamp::from_millis(45 * 60_000 - 1)));
    assert!(booked.overdue(Timestamp::from_millis(45 * 60_000)));
    assert!(
        !a_move(MovePhase::Switched).overdue(Timestamp::from_millis(3_600_000)),
        "past the switch, it ends"
    );
}

#[test]
fn every_move_under_way_goes_on_with_no_word_from_an_agent() {
    let later = Timestamp::from_millis(24 * 3_600_000);
    for phase in MovePhase::ALL.into_iter().filter(|phase| phase.in_flight()) {
        let since = Some(Timestamp::from_millis(0));
        let moving = Move { names_at: since, led_at: since, ..a_move(phase) };
        assert!(
            moving.overdue(later) || moving.start_overdue(later) || moving.window_over(later),
            "{phase:?}"
        );
    }
    let switched = a_move(MovePhase::Switched);
    assert!(!switched.start_overdue(Timestamp::from_millis(15 * 60_000 - 1)));
    assert!(switched.start_overdue(Timestamp::from_millis(15 * 60_000)));
}

/// The app runs on one server at a time: the one it leaves until it stops (it holds once staged), the target from
/// the switch; the one it left forwards from the switch to the end.
#[test]
fn each_server_has_its_part_by_the_moves_phase() {
    let (from, to, other) = (server("srv_1"), server("srv_2"), server("srv_3"));
    let parts = [
        (MovePhase::Booked, None, Some(MovePart::Arriving)),
        (MovePhase::Staged, Some(MovePart::Leaving), Some(MovePart::Arriving)),
        (MovePhase::Switched, Some(MovePart::Forwarding), Some(MovePart::Arrived)),
        (MovePhase::Started, Some(MovePart::Forwarding), None),
        (MovePhase::Done, None, None),
        (MovePhase::Cancelled, None, None),
    ];
    for (phase, leaving, taking) in parts {
        let moving = a_move(phase);
        assert_eq!((moving.part_of(&from), moving.part_of(&to)), (leaving, taking), "{phase:?}");
        assert_eq!(moving.part_of(&other), None, "{phase:?}");
        let forwarding = leaving == Some(MovePart::Forwarding);
        assert_eq!(
            moving.forwards_to(&to),
            forwarding,
            "the target hears from the server it left: {phase:?}"
        );
        assert!(!moving.forwards_to(&from) && !moving.forwards_to(&other));
    }
}
