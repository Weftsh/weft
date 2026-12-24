use proptest::prelude::*;

use super::*;
use crate::ids::{MoveId, ProjectId, TeamId};
use crate::moves::{MoveCause, MovePhase};
use crate::placement::ServerLabel;
use crate::spreads::{Spread, SpreadPhase};

const NOW: u64 = 1_000_000;

fn id(name: &str) -> ServerId {
    ServerId::parse(name).unwrap()
}

fn record(name: &str, quiet_for_ms: u64, memory_mb: u64) -> ServerRecord {
    ServerRecord {
        id: id(name),
        team: TeamId::first(),
        agent_version: "0.1.0".to_owned(),
        first_seen: Timestamp::from_millis(0),
        last_seen: Timestamp::from_millis(NOW - quiet_for_ms),
        memory_mb: Some(memory_mb),
        cpus: None,
        arch: None,
        address: None,
        standing: Standing::Active,
        labels: ServerLabel::every(),
        updates_itself: false,
        router_down: false,
        edge_ready: false,
        edge_address: None,
        builds_ahead: false,
        plain_processes: false,
        takes_spreads: false,
        takes_memory: false,
        router_key: None,
        held: Default::default(),
        offline_since: None,
        bucket_away: None,
        router_version: None,
    }
}

fn app(project: &str, environment: EnvTarget, server: &str, memory_mb: u64) -> Placement {
    Placement {
        project: ProjectId::parse(project).unwrap(),
        environment,
        server: id(server),
        memory_mb,
        placed_at: Timestamp::from_millis(0),
    }
}

fn now() -> Timestamp {
    Timestamp::from_millis(NOW)
}

fn targets(plan: &[Failover]) -> Vec<(String, EnvTarget, Option<String>)> {
    plan.iter()
        .map(|step| match step {
            Failover::Move { app, to } => (app.project.to_string(), app.environment, Some(to.to_string())),
            Failover::Stay { app, .. } => (app.project.to_string(), app.environment, None),
        })
        .collect()
}

#[test]
fn an_agent_is_quiet_once_it_has_not_called_for_thirty_seconds() {
    assert!(!quiet(&record("srv_a", 29_999, 4096), now()));
    assert!(quiet(&record("srv_a", 30_000, 4096), now()));
    let retired = ServerRecord { standing: Standing::Retired, ..record("srv_a", 600_000, 4096) };
    assert!(!quiet(&retired, now()), "a retired server runs nothing to fail over");
}

#[test]
fn a_control_plane_waits_a_minute_after_it_starts() {
    let started = Timestamp::from_millis(NOW - 59_999);
    assert!(in_grace(started, now()));
    assert!(!in_grace(Timestamp::from_millis(NOW - 60_000), now()));
}

#[test]
fn production_goes_first_to_the_server_with_the_most_room_and_each_app_takes_its_room() {
    let failed = record("srv_a", 40_000, 4096);
    let servers = [failed.clone(), record("srv_b", 0, 1024), record("srv_c", 0, 768)];
    let placements = [
        app("blog", EnvTarget::Preview, "srv_a", 256),
        app("shop", EnvTarget::Production, "srv_a", 512),
        app("docs", EnvTarget::Production, "srv_a", 512),
    ];
    let plan = plan(&failed, &servers, &placements, &[], &[], now());
    assert_eq!(
        targets(&plan),
        [
            ("docs".to_owned(), EnvTarget::Production, Some("srv_b".to_owned())),
            ("shop".to_owned(), EnvTarget::Production, Some("srv_c".to_owned())),
            ("blog".to_owned(), EnvTarget::Preview, Some("srv_b".to_owned())),
        ]
    );
}

#[test]
fn never_chooses_a_quiet_draining_or_other_teams_server() {
    let failed = record("srv_a", 40_000, 4096);
    let other_team = ServerRecord { team: TeamId::parse("team_other").unwrap(), ..record("srv_x", 0, 8192) };
    let draining = ServerRecord { standing: Standing::Draining, ..record("srv_d", 0, 8192) };
    // Quiet for 31 s: still online by the minute that tells a team, but not one to start apps on.
    let quiet_one = record("srv_q", 31_000, 8192);
    let servers = [failed.clone(), other_team, draining, quiet_one, record("srv_b", 0, 1024)];
    let placements = [app("shop", EnvTarget::Production, "srv_a", 512)];
    let plan = plan(&failed, &servers, &placements, &[], &[], now());
    assert_eq!(targets(&plan), [("shop".to_owned(), EnvTarget::Production, Some("srv_b".to_owned()))]);
}

#[test]
fn counts_the_room_booked_moves_hold() {
    let failed = record("srv_a", 40_000, 4096);
    let servers = [failed.clone(), record("srv_b", 0, 1024), record("srv_c", 0, 768)];
    let booked = Move {
        id: MoveId::parse("mov_1").unwrap(),
        team: TeamId::first(),
        project: ProjectId::parse("other").unwrap(),
        environment: EnvTarget::Production,
        from: id("srv_c"),
        to: id("srv_b"),
        memory_mb: 768,
        phase: MovePhase::Booked,
        cause: MoveCause::Drain,
        booked_at: Timestamp::from_millis(0),
        changed_at: Timestamp::from_millis(0),
        names_at: None,
        led_at: None,
        why: None,
    };
    let placements = [app("shop", EnvTarget::Production, "srv_a", 512)];
    let plan = plan(&failed, &servers, &placements, &[booked], &[], now());
    assert_eq!(targets(&plan), [("shop".to_owned(), EnvTarget::Production, Some("srv_c".to_owned()))]);
}

#[test]
fn an_app_with_nowhere_to_go_stays_and_says_why() {
    let failed = record("srv_a", 40_000, 4096);
    let servers = [failed.clone(), record("srv_b", 0, 600)];
    let placements =
        [app("shop", EnvTarget::Production, "srv_a", 512), app("docs", EnvTarget::Production, "srv_a", 512)];
    let plan = plan(&failed, &servers, &placements, &[], &[], now());
    assert_eq!(
        targets(&plan),
        [
            ("docs".to_owned(), EnvTarget::Production, Some("srv_b".to_owned())),
            ("shop".to_owned(), EnvTarget::Production, None),
        ]
    );
    let Some(Failover::Stay { why, .. }) = plan.last() else { panic!("{plan:?}") };
    assert_eq!(
        *why,
        NoPlacement::NotEnoughMemory { label: "prod".to_owned(), need_mb: 512, most_free_mb: 88 }
    );

    let alone = plan_for_one(&failed);
    assert_eq!(alone, [NoPlacement::AllOffline("prod".to_owned())]);
}

fn plan_for_one(failed: &ServerRecord) -> Vec<NoPlacement> {
    let placements = [app("shop", EnvTarget::Production, "srv_a", 512)];
    plan(failed, std::slice::from_ref(failed), &placements, &[], &[], now())
        .into_iter()
        .filter_map(|step| match step {
            Failover::Stay { why, .. } => Some(why),
            Failover::Move { .. } => None,
        })
        .collect()
}

fn spread(project: &str, server: &str, phase: SpreadPhase, memory_mb: u64) -> Spread {
    Spread {
        team: TeamId::first(),
        project: ProjectId::parse(project).unwrap(),
        server: id(server),
        memory_mb,
        phase,
        made_at: Timestamp::from_millis(0),
        left_at: (phase == SpreadPhase::Leaving).then(|| Timestamp::from_millis(0)),
    }
}

fn to(name: &str) -> Option<String> {
    Some(name.to_owned())
}

#[test]
fn a_production_goes_to_its_serving_spread_whose_room_becomes_the_homes() {
    let failed = record("srv_a", 40_000, 4096);
    let servers = [failed.clone(), record("srv_b", 0, 1024), record("srv_c", 0, 4096)];
    let placements =
        [app("shop", EnvTarget::Production, "srv_a", 512), app("shop", EnvTarget::Preview, "srv_a", 256)];
    let spreads = [spread("shop", "srv_b", SpreadPhase::Serving, 512)];
    let steps = plan(&failed, &servers, &placements, &[], &spreads, now());
    assert_eq!(
        targets(&steps),
        [
            ("shop".to_owned(), EnvTarget::Production, to("srv_b")),
            ("shop".to_owned(), EnvTarget::Preview, to("srv_c"))
        ],
        "the preview is no spread's: it goes where placement would put it"
    );

    // Its spread held all srv_b's room but its own: there is still room for the home, and for nothing else.
    let full = [failed.clone(), record("srv_b", 0, 512), record("srv_c", 0, 4096)];
    let steps = plan(&failed, &full, &placements, &[], &spreads, now());
    assert_eq!(targets(&steps)[0], ("shop".to_owned(), EnvTarget::Production, to("srv_b")));
    assert_eq!(targets(&steps)[1], ("shop".to_owned(), EnvTarget::Preview, to("srv_c")));
}

#[test]
fn a_serving_spread_on_a_quiet_server_is_passed_by() {
    let failed = record("srv_a", 40_000, 4096);
    let servers = [failed.clone(), record("srv_b", 31_000, 4096), record("srv_c", 0, 1024)];
    let placements = [app("shop", EnvTarget::Production, "srv_a", 512)];
    let spreads = [spread("shop", "srv_b", SpreadPhase::Serving, 512)];
    let steps = plan(&failed, &servers, &placements, &[], &spreads, now());
    assert_eq!(targets(&steps), [("shop".to_owned(), EnvTarget::Production, to("srv_c"))]);
}

#[test]
fn never_starts_an_app_where_its_spread_starts_or_leaves() {
    let failed = record("srv_a", 40_000, 4096);
    let servers =
        [failed.clone(), record("srv_b", 0, 8192), record("srv_c", 0, 8192), record("srv_d", 0, 1024)];
    let placements = [app("shop", EnvTarget::Production, "srv_a", 512)];
    let spreads = [
        spread("shop", "srv_b", SpreadPhase::Starting, 512),
        spread("shop", "srv_c", SpreadPhase::Leaving, 512),
    ];
    let steps = plan(&failed, &servers, &placements, &[], &spreads, now());
    assert_eq!(targets(&steps), [("shop".to_owned(), EnvTarget::Production, to("srv_d"))]);

    let steps = plan(&failed, &servers[..3], &placements, &[], &spreads, now());
    assert_eq!(targets(&steps), [("shop".to_owned(), EnvTarget::Production, None)]);
}

#[test]
fn counts_the_room_other_apps_spreads_hold() {
    let failed = record("srv_a", 40_000, 4096);
    let servers = [failed.clone(), record("srv_b", 0, 1024), record("srv_c", 0, 768)];
    let placements = [app("shop", EnvTarget::Production, "srv_a", 512)];
    let spreads = [spread("other", "srv_b", SpreadPhase::Leaving, 768)];
    let steps = plan(&failed, &servers, &placements, &[], &spreads, now());
    assert_eq!(targets(&steps), [("shop".to_owned(), EnvTarget::Production, to("srv_c"))]);
}

proptest! {
    #[test]
    fn a_plan_never_gives_a_server_more_than_it_has_room_for(
        sizes in proptest::collection::vec(0u64..4096, 1..5),
        apps in proptest::collection::vec((any::<bool>(), 1u64..1024), 0..8),
    ) {
        let failed = record("srv_a", 40_000, 8192);
        let mut servers = vec![failed.clone()];
        servers.extend(sizes.iter().enumerate().map(|(i, mb)| record(&format!("srv_{i}"), 0, *mb)));
        let placements: Vec<Placement> = apps
            .iter()
            .enumerate()
            .map(|(i, (production, mb))| {
                let environment = if *production { EnvTarget::Production } else { EnvTarget::Preview };
                app(&format!("prj_{i}"), environment, "srv_a", *mb)
            })
            .collect();
        let plan = plan(&failed, &servers, &placements, &[], &[], now());
        prop_assert_eq!(plan.len(), placements.len());
        for server in servers.iter().skip(1) {
            let given: u64 = plan
                .iter()
                .filter_map(|step| match step {
                    Failover::Move { app, to } if *to == server.id => Some(app.memory_mb),
                    _ => None,
                })
                .sum();
            prop_assert!(given <= server.memory_mb.unwrap_or(0), "{} given {given} MB", server.id);
        }
    }
}
