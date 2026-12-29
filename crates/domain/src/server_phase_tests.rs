use std::collections::BTreeSet;

use super::*;
use crate::cloud::CloudKind;
use crate::ids::ServerId;
use crate::placement::ServerLabel;

const SPEC: &str = include_str!("../../../specs/tla/ServerLifecycle.tla");

fn row(machine: &str, created_s: u64) -> CloudServer {
    CloudServer {
        id: ServerId::parse("srv_1").unwrap(),
        team: crate::ids::TeamId::first(),
        kind: CloudKind::Hetzner,
        machine: crate::machine_id::MachineId::parse(machine).ok(),
        region: "fra1".to_owned(),
        created_at: Timestamp::from_millis(created_s * 1_000),
        size: None,
        price: None,
    }
}

fn record(standing: Standing) -> ServerRecord {
    ServerRecord {
        id: ServerId::parse("srv_1").unwrap(),
        team: crate::ids::TeamId::first(),
        agent_version: "0.1.0".to_owned(),
        first_seen: Timestamp::from_millis(0),
        last_seen: Timestamp::from_millis(0),
        memory_mb: None,
        cpus: None,
        arch: None,
        address: None,
        standing,
        labels: ServerLabel::every(),
        updates_itself: false,
        router_down: false,
        edge_ready: false,
        edge_address: None,
        builds_ahead: false,
        plain_processes: false,
        takes_spreads: false,
        takes_memory: false,
        runs_services: false,
        services_mb: 0,
        router_key: None,
        held: Default::default(),
        offline_since: None,
        bucket_away: None,
        router_version: None,
    }
}

fn between<'a>(text: &'a str, start: &str, end: &str) -> &'a str {
    let from = text.find(start).unwrap() + start.len();
    let to = text[from..].find(end).unwrap() + from;
    &text[from..to]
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
    assert_eq!(code, spec, "server_phase.rs and ServerLifecycle.tla disagree");
}

#[test]
fn the_rust_phases_equal_the_tla_model() {
    let spec: BTreeSet<String> =
        between(SPEC, "States == {", "}").split(',').map(|s| s.trim().trim_matches('"').to_owned()).collect();
    let code: BTreeSet<String> = ServerPhase::ALL.iter().map(|p| p.as_str().to_owned()).collect();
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
fn reads_the_phase_from_the_row_and_the_record() {
    assert_eq!(phase_of(&row("", 0), None), ServerPhase::Reserved);
    assert_eq!(phase_of(&row("4711", 0), None), ServerPhase::Booting);
    assert_eq!(phase_of(&row("4711", 0), Some(&record(Standing::Active))), ServerPhase::Active);
    assert_eq!(phase_of(&row("4711", 0), Some(&record(Standing::Draining))), ServerPhase::Draining);
    assert_eq!(phase_of(&row("4711", 0), Some(&record(Standing::Retired))), ServerPhase::Retired);
}

#[test]
fn gives_up_on_a_machine_only_once_its_boot_deadline_passes_without_a_call() {
    let deadline = BOOT_DEADLINE.as_secs();
    let at = |s: u64| Timestamp::from_millis(s * 1_000);
    assert!(!lost(&row("4711", 0), None, at(deadline - 1)));
    assert!(lost(&row("4711", 0), None, at(deadline)));
    assert!(!lost(&row("4711", 0), Some(&record(Standing::Active)), at(deadline * 4)), "it called in");
    assert!(!lost(&row("", 0), None, at(deadline * 4)), "a reservation is settled first, by listing");
}

#[test]
fn settles_a_reservation_only_once_no_answer_can_still_be_on_its_way() {
    let settles = RESERVATION_SETTLES.as_secs();
    let at = |s: u64| Timestamp::from_millis(s * 1_000);
    assert!(!unsettled(&row("", 0), at(settles - 1)));
    assert!(unsettled(&row("", 0), at(settles)));
    assert!(!unsettled(&row("4711", 0), at(settles)), "its machine's id is recorded");
}

#[test]
fn names_the_machine_after_the_server() {
    assert_eq!(machine_name(&ServerId::parse("srv_k3vq9x2m").unwrap()), "weft-srv-k3vq9x2m");
}

#[test]
fn keeps_a_reservation_in_no_list_until_it_is_retired_and_quiet() {
    let quiet = Timestamp::from_millis(crate::server::OFFLINE_AFTER.as_millis() as u64);
    let calling = Timestamp::from_millis(0);
    for standing in [Standing::Active, Standing::Draining] {
        assert!(kept_unlisted(Some(&record(standing)), quiet), "an app may be placed on it: {standing:?}");
    }
    assert!(kept_unlisted(Some(&record(Standing::Retired)), calling), "its machine is there: it calls in");
    assert!(!kept_unlisted(Some(&record(Standing::Retired)), quiet));
    assert!(!kept_unlisted(None, calling), "never made");
}
