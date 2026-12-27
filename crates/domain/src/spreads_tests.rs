use std::collections::BTreeSet;

use super::*;
use crate::env::EnvTarget;
use crate::placement::ServerLabel;

const SPEC: &str = include_str!("../../../specs/tla/Spreads.tla");

fn between<'a>(text: &'a str, start: &str, end: &str) -> &'a str {
    let from = text.find(start).unwrap() + start.len();
    let to = text[from..].find(end).unwrap() + from;
    &text[from..to]
}

fn server(id: &str) -> ServerId {
    ServerId::parse(id).unwrap()
}

fn at(seconds: u64) -> Timestamp {
    Timestamp::from_millis(seconds * 1000)
}

fn home() -> Placement {
    Placement {
        project: ProjectId::parse("shop").unwrap(),
        environment: EnvTarget::Production,
        server: server("srv_1"),
        memory_mb: 512,
        placed_at: at(0),
    }
}

fn spread(on: &str, phase: SpreadPhase) -> Spread {
    Spread {
        team: TeamId::first(),
        project: ProjectId::parse("shop").unwrap(),
        server: server(on),
        memory_mb: 512,
        phase,
        made_at: at(0),
        left_at: (phase == SpreadPhase::Leaving).then(|| at(100)),
    }
}

fn capacity(id: &str, reserved: u64) -> ServerCapacity {
    ServerCapacity {
        id: server(id),
        labels: ServerLabel::every(),
        online: true,
        memory_total_mb: 2048,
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
    assert_eq!(code, spec, "spreads.rs and Spreads.tla disagree");
}

#[test]
fn the_rust_phases_equal_the_tla_model() {
    let spec: BTreeSet<String> =
        between(SPEC, "Phases == {", "}").split(',').map(|s| s.trim().trim_matches('"').to_owned()).collect();
    let code: BTreeSet<String> = SpreadPhase::ALL.iter().map(|p| p.as_str().to_owned()).collect();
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
fn a_serving_spread_ends_by_leaving_and_a_starting_one_at_once() {
    assert_eq!(SpreadPhase::Serving.after(SpreadEvent::End), Some(SpreadPhase::Leaving));
    assert_eq!(SpreadPhase::Starting.after(SpreadEvent::End), Some(SpreadPhase::None));
    assert_eq!(SpreadPhase::Leaving.after(SpreadEvent::End), None);
    assert_eq!(SpreadPhase::Serving.after(SpreadEvent::Gone), None, "serving is never gone at once");
    assert_eq!(SpreadPhase::Leaving.after(SpreadEvent::Gone), Some(SpreadPhase::None));
}

#[test]
fn only_a_serving_spread_is_made_the_home() {
    for phase in SpreadPhase::ALL {
        let promoted = phase.after(SpreadEvent::Promote);
        assert_eq!(promoted.is_some(), phase == SpreadPhase::Serving, "{phase:?}");
    }
}

#[test]
fn phases_and_events_read_back_as_written() {
    for phase in SpreadPhase::ALL {
        assert_eq!(SpreadPhase::parse(phase.as_str()), Some(phase));
    }
    assert_eq!(SpreadPhase::parse("gone"), None);
    let events: BTreeSet<&str> = TRANSITIONS.iter().map(|(_, e, _)| e.as_str()).collect();
    assert_eq!(events.len(), 6, "every event has a word of its own");
    assert!(SpreadPhase::Leaving.runs() && !SpreadPhase::None.runs());
}

#[test]
fn a_leaving_spread_goes_only_after_its_window_and_once_every_other_server_has_called() {
    let leaving = spread("srv_2", SpreadPhase::Leaving);
    let after_window = at(100).plus(LEAVE_WINDOW);
    assert!(leaving.may_go(after_window, &[at(101)]));
    assert!(!leaving.may_go(after_window.minus(Duration::from_secs(1)), &[at(101)]), "within the window");
    assert!(!leaving.may_go(after_window, &[at(101), at(100)]), "a router has not fetched a table since");
    let unpublished = Spread { left_at: None, ..leaving };
    assert!(!unpublished.may_go(after_window, &[at(101)]), "the names have not left it yet");
    let serving = Spread { left_at: Some(at(100)), ..spread("srv_2", SpreadPhase::Serving) };
    assert!(!serving.may_go(after_window, &[at(101)]), "serving");
}

#[test]
fn refuses_to_spread_onto_the_home_or_a_server_already_running_the_app() {
    let spreads = [spread("srv_2", SpreadPhase::Leaving)];
    assert_eq!(spreadable(&home(), &spreads, &capacity("srv_1", 0)), Err(NoSpread::Home(server("srv_1"))));
    assert_eq!(spreadable(&home(), &spreads, &capacity("srv_2", 0)), Err(NoSpread::RunsIt(server("srv_2"))));
    assert_eq!(spreadable(&home(), &spreads, &capacity("srv_3", 0)), Ok(()));
}

#[test]
fn refuses_a_server_offline_draining_or_unlabelled_or_without_room() {
    let offline = ServerCapacity { online: false, ..capacity("srv_3", 0) };
    assert_eq!(spreadable(&home(), &[], &offline), Err(NoSpread::NotTaking(server("srv_3"))));
    let previews =
        ServerCapacity { labels: ServerLabel::parse_set("preview").unwrap(), ..capacity("srv_3", 0) };
    assert_eq!(spreadable(&home(), &[], &previews), Err(NoSpread::NotTaking(server("srv_3"))));
    let full = capacity("srv_3", 1600);
    let refused = spreadable(&home(), &[], &full);
    assert_eq!(refused, Err(NoSpread::NoRoom { server: server("srv_3"), free_mb: 448, need_mb: 512 }));
    assert_eq!(refused.unwrap_err().to_string(), "srv_3 has 448 MB free, and the app needs 512 MB");
}

#[test]
fn spreads_to_the_server_with_the_most_room_that_may_take_it() {
    let servers =
        [capacity("srv_1", 0), capacity("srv_2", 512), capacity("srv_3", 1024), capacity("srv_4", 0)];
    let chosen = choose_target(&home(), &[], &servers, |id| id != &server("srv_4"));
    assert_eq!(chosen, Some(server("srv_2")), "the home and a server it may not take are passed over");
    assert_eq!(choose_target(&home(), &[spread("srv_2", SpreadPhase::Serving)], &servers[..3], |_| true), {
        Some(server("srv_3"))
    });
    assert_eq!(choose_target(&home(), &[], &servers[..1], |_| true), None, "only its home");
}

/// shop at home on srv_1 with `memory_mb` set aside, asked of srv_2 with `free_mb` free: what the store answers
/// (`weft_testkit::spread_store_figures`), and what is chosen among srv_2 alone.
fn asked_of(memory_mb: u64, takes_memory: bool, free_mb: u64) -> Result<(), NoSpread> {
    let home = Placement { memory_mb, ..home() };
    let target = ServerCapacity { memory_total_mb: 4096, takes_memory, ..capacity("srv_2", 4096 - free_mb) };
    let answer = spreadable(&home, &[], &target);
    let chosen = choose_target(&home, &[], &[target], |_| true);
    assert_eq!(chosen.is_some(), answer.is_ok(), "{answer:?}");
    answer
}

#[test]
fn a_spread_needs_what_its_home_has_where_the_agent_takes_figures_and_else_the_default() {
    let no_room = |free_mb, need_mb| Err(NoSpread::NoRoom { server: server("srv_2"), free_mb, need_mb });
    assert_eq!(asked_of(128, true, 200), Ok(()));
    assert_eq!(asked_of(128, true, 100), no_room(100, 128));
    assert_eq!(asked_of(128, false, 600), Ok(()));
    assert_eq!(asked_of(128, false, 200), no_room(200, 512));
    for takes_memory in [true, false] {
        assert_eq!(asked_of(512, takes_memory, 512), Ok(()));
        assert_eq!(asked_of(512, takes_memory, 511), no_room(511, 512));
    }
}

#[test]
fn a_production_never_spreads_where_the_agent_would_give_it_less_than_its_home() {
    assert_eq!(asked_of(2048, true, 2100), Ok(()));
    let less = asked_of(2048, false, 3000);
    assert_eq!(less, Err(NoSpread::LessMemory { server: server("srv_2"), has_mb: 2048 }));
    assert_eq!(
        less.unwrap_err().to_string(),
        "srv_2's agent is from before memory settings, and would give the app less than the 2048 MB it has"
    );
}

#[test]
fn a_small_production_spreads_first_where_the_agent_takes_its_figure() {
    let small = Placement { memory_mb: 128, ..home() };
    let newer = |reserved| ServerCapacity { takes_memory: true, ..capacity("srv_3", reserved) };
    let chosen = |home: &Placement, reserved| {
        choose_target(home, &[], &[capacity("srv_2", 0), newer(reserved)], |_| true)
    };
    assert_eq!(chosen(&small, 1848), Some(server("srv_3")), "200 MB free");
    assert_eq!(chosen(&small, 1948), Some(server("srv_2")), "100 MB free: no other can take it");
    assert_eq!(
        chosen(&home(), 1024),
        Some(server("srv_2")),
        "one with the default goes by free memory alone"
    );
}

#[test]
fn a_spread_holds_its_room_from_its_start_until_it_is_gone() {
    let spreads = [
        spread("srv_2", SpreadPhase::Starting),
        spread("srv_3", SpreadPhase::Leaving),
        spread("srv_4", SpreadPhase::None),
    ];
    let held =
        with_spreads(vec![capacity("srv_2", 0), capacity("srv_3", 100), capacity("srv_4", 0)], &spreads);
    let reserved: Vec<u64> = held.iter().map(|c| c.memory_reserved_mb).collect();
    assert_eq!(reserved, [512, 612, 0]);
}

#[test]
fn the_names_point_at_the_home_and_every_serving_spread() {
    let spreads = [
        spread("srv_2", SpreadPhase::Serving),
        spread("srv_3", SpreadPhase::Starting),
        spread("srv_4", SpreadPhase::Leaving),
        Spread { project: ProjectId::parse("blog").unwrap(), ..spread("srv_5", SpreadPhase::Serving) },
    ];
    let named: Vec<String> = serving(&home(), &spreads).iter().map(|s| s.as_str().to_owned()).collect();
    assert_eq!(named, ["srv_1", "srv_2"]);
}

#[test]
fn a_drain_ends_its_servers_spreads_in_its_own_step() {
    let drained = server("srv_2");
    assert_eq!(on_drain(&spread("srv_2", SpreadPhase::Starting), &drained), Some(SpreadPhase::None));
    assert_eq!(on_drain(&spread("srv_2", SpreadPhase::Serving), &drained), Some(SpreadPhase::Leaving));
    assert_eq!(on_drain(&spread("srv_2", SpreadPhase::Leaving), &drained), None);
    assert_eq!(on_drain(&spread("srv_3", SpreadPhase::Serving), &drained), None, "another server's");
}

/// A deploy set 2048 aside at the home, and srv_2 has no room for that beside its other apps (decision 1028).
#[test]
fn a_spread_that_ended_for_want_of_memory_starts_again_only_where_there_is_room() {
    let home = Placement { memory_mb: 2048, ..home() };
    let on = |id: &str, total_mb: u64, others_mb: u64| ServerCapacity {
        memory_total_mb: total_mb,
        takes_memory: true,
        ..capacity(id, others_mb)
    };
    let goes = |spreads: &[Spread], pool: &[ServerCapacity]| {
        choose_target(&home, spreads, &with_spreads(pool.to_vec(), spreads), |_| true)
    };
    let short = on("srv_2", 4096, 2560);
    let roomy = on("srv_3", 2560, 0);
    let leaving = [spread("srv_2", SpreadPhase::Leaving)];
    for spreads in [&leaving[..], &[]] {
        assert_eq!(goes(spreads, std::slice::from_ref(&short)), None, "with {} there", spreads.len());
        assert_eq!(goes(spreads, &[short.clone(), roomy.clone()]), Some(server("srv_3")), "elsewhere");
    }
    assert_eq!(goes(&[], &[on("srv_2", 4096, 2048)]), Some(server("srv_2")), "once there is room again");
}
