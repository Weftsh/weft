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
        runs_services: false,
        services_mb: 0,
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
            Failover::Move { app, to, .. } => {
                (app.project.to_string(), app.environment, Some(to.to_string()))
            }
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

/// A server calling now, whose agent takes memory figures.
fn takes(name: &str, memory_mb: u64) -> ServerRecord {
    ServerRecord { takes_memory: true, ..record(name, 0, memory_mb) }
}

/// Where each of `apps`, in the order the plan has them, goes among `others` and the figure it gets there, or why it
/// stays. srv_a, where they are, has failed.
fn lands_on(
    others: &[ServerRecord],
    apps: &[Placement],
    spreads: &[Spread],
) -> Vec<Result<(String, u64), String>> {
    let failed = record("srv_a", 40_000, 65_536);
    let servers: Vec<ServerRecord> = [&failed].into_iter().chain(others).cloned().collect();
    let said = |step| match step {
        Failover::Move { to, memory_mb, .. } => Ok((to.to_string(), memory_mb)),
        Failover::Stay { why, .. } => Err(why.to_string()),
    };
    plan(&failed, &servers, apps, &[], spreads, now()).into_iter().map(said).collect()
}

/// The same of shop's production alone, with `memory_mb` set aside.
fn shop_lands(memory_mb: u64, others: &[ServerRecord]) -> Result<(String, u64), String> {
    lands_on(others, &[app("shop", EnvTarget::Production, "srv_a", memory_mb)], &[]).remove(0)
}

fn on(server: &str, memory_mb: u64) -> Result<(String, u64), String> {
    Ok((server.to_owned(), memory_mb))
}

#[test]
fn an_app_keeps_its_figure_where_a_server_has_room_for_it_and_else_gets_the_default() {
    assert_eq!(shop_lands(2048, &[takes("srv_b", 700)]), on("srv_b", 512));
    assert_eq!(shop_lands(2048, &[takes("srv_b", 700), takes("srv_c", 2100)]), on("srv_c", 2048));
    assert_eq!(shop_lands(2048, &[record("srv_b", 0, 9000), takes("srv_c", 2100)]), on("srv_c", 2048));
    assert_eq!(shop_lands(2048, &[takes("srv_b", 600), record("srv_c", 0, 900)]), on("srv_b", 512));
    assert_eq!(shop_lands(2048, &[takes("srv_b", 500), record("srv_c", 0, 900)]), on("srv_c", 512));
}

#[test]
fn an_app_with_less_than_the_default_needs_the_default_on_an_older_agent() {
    assert!(shop_lands(128, &[record("srv_b", 0, 200)]).is_err());
    assert_eq!(shop_lands(128, &[record("srv_b", 0, 600)]), on("srv_b", 512));
    assert_eq!(shop_lands(128, &[record("srv_b", 0, 600), takes("srv_c", 200)]), on("srv_c", 128));
}

#[test]
fn an_app_that_stays_says_what_it_would_have_needed_at_least() {
    let says = "no server labelled `prod` has 512 MB free (the most free is 88 MB)";
    assert_eq!(shop_lands(2048, &[takes("srv_b", 88)]), Err(says.to_owned()));
    assert_eq!(shop_lands(2048, &[takes("srv_b", 88), record("srv_c", 0, 60)]), Err(says.to_owned()));
}

/// `must-fail-roomless` in `specs/tla/ServerFailover.tla`: room is counted with what each app before it got.
#[test]
fn each_app_takes_the_room_of_the_figure_it_got_production_first() {
    let apps = [
        app("blog", EnvTarget::Preview, "srv_a", 1000),
        app("docs", EnvTarget::Production, "srv_a", 2048),
        app("shop", EnvTarget::Production, "srv_a", 2048),
    ];
    let room = |memory_mb| lands_on(&[takes("srv_b", memory_mb)], &apps, &[]);
    assert_eq!(room(1280), [on("srv_b", 512), on("srv_b", 512), on("srv_b", 256)]);
    let full = "no server labelled `preview` has 256 MB free (the most free is 0 MB)";
    assert_eq!(room(2560), [on("srv_b", 2048), on("srv_b", 512), Err(full.to_owned())]);
}

#[test]
fn a_serving_spread_comes_first_with_what_its_server_holds_the_app_to() {
    let shop = [app("shop", EnvTarget::Production, "srv_a", 2048)];
    let lands = |home: ServerRecord, spread_mb| {
        let serving = [spread("shop", "srv_b", SpreadPhase::Serving, spread_mb)];
        lands_on(&[home, takes("srv_c", 9000)], &shop, &serving).remove(0)
    };
    assert_eq!(lands(takes("srv_b", 2048), 2048), on("srv_b", 2048), "its own room counts as free");
    assert_eq!(lands(record("srv_b", 0, 600), 512), on("srv_b", 512), "srv_c has room for all of it");
}

proptest! {
    #[test]
    fn a_plan_never_gives_a_server_more_than_it_has_room_for(
        sizes in proptest::collection::vec((0u64..4096, any::<bool>()), 1..5),
        apps in proptest::collection::vec((any::<bool>(), 1u64..3000), 0..8),
    ) {
        let failed = record("srv_a", 40_000, 8192);
        let mut servers = vec![failed.clone()];
        servers.extend(sizes.iter().enumerate().map(|(i, (mb, takes_memory))| {
            ServerRecord { takes_memory: *takes_memory, ..record(&format!("srv_{i}"), 0, *mb) }
        }));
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
                    Failover::Move { to, memory_mb, .. } if *to == server.id => Some(*memory_mb),
                    _ => None,
                })
                .sum();
            prop_assert!(given <= server.memory_mb.unwrap_or(0), "{} given {given} MB", server.id);
        }
    }
}

#[test]
fn a_failed_servers_app_goes_to_the_server_without_a_service() {
    let served = ServerRecord { services_mb: 512, ..takes("srv_b", 2048) };
    assert_eq!(shop_lands(512, &[served.clone(), takes("srv_c", 2048)]), on("srv_c", 512));
    assert_eq!(shop_lands(2048, &[served]), on("srv_b", 512), "1536 MB are free there, and not 2048");
}
