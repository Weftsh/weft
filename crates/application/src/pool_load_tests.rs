use std::collections::BTreeSet;

use weft_domain::{
    CustomDomain, MinuteTotals, Move, MoveCause, MoveId, MovePhase, PoolLimit, PoolServer, ServerId,
    ServerLabel, Spread, SpreadPhase, Standing, TeamId,
};

use super::*;

/// 10:00 on some day, plus 40 s: the last whole minute read is 09:59, and the window starts at 09:45.
const NOW: u64 = 1_800_000_000_000 - 1_800_000_000_000 % MINUTE_MS + 40_000;

fn now() -> Timestamp {
    Timestamp::from_millis(NOW)
}

fn minute(i: u64) -> u64 {
    window_start(&ScalingPolicy::default(), now()) + i * MINUTE_MS
}

fn project(id: &str) -> ProjectId {
    ProjectId::parse(id).unwrap()
}

fn server_id(id: &str) -> ServerId {
    ServerId::parse(id).unwrap()
}

fn row(revision: &str, server: &str, i: u64, requests: u64, p95_us: u64, cpu_ms: Option<u64>) -> MetricRow {
    MetricRow {
        revision: revision.to_owned(),
        server: server.to_owned(),
        minute: minute(i),
        totals: MinuteTotals { requests, p95_us, cpu_ms, ..MinuteTotals::default() },
    }
}

fn placed(id: &str, environment: EnvTarget, server: &str) -> Placement {
    Placement {
        project: project(id),
        environment,
        server: server_id(server),
        memory_mb: 512,
        placed_at: Timestamp::from_millis(0),
    }
}

fn record(id: &str, cpus: Option<u32>) -> ServerRecord {
    ServerRecord {
        id: server_id(id),
        team: TeamId::first(),
        agent_version: "0.1.0".to_owned(),
        first_seen: Timestamp::from_millis(0),
        last_seen: now(),
        memory_mb: Some(4096),
        cpus,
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

fn pool(ids: &[&str]) -> Pool {
    let servers = ids
        .iter()
        .map(|id| PoolServer {
            id: server_id(id),
            state: PoolState::Active,
            removable: true,
            movable: true,
            edge: false,
            has_services: false,
            memory_total_mb: 4096,
            memory_reserved_mb: 0,
            apps: 0,
            takes_spreads: false,
            takes_memory: false,
            arch: None,
            labels: weft_domain::ServerLabel::every(),
            load: ServerLoad::default(),
        })
        .collect();
    Pool {
        servers,
        waiting_mb: 0,
        waited_for: BTreeSet::new(),
        limit: PoolLimit::of(5, 0, 0),
        spreads: Vec::new(),
        under_way: Vec::new(),
        wait_for_memory: BTreeSet::new(),
    }
}

fn loads(pool: &Pool) -> Vec<ServerLoad> {
    pool.servers.iter().map(|s| s.load.clone()).collect()
}

fn read(rows: Vec<(ProjectId, MetricRow)>, placements: Vec<Placement>, records: &[ServerRecord]) -> Pool {
    let mut pool = pool(&["srv_a", "srv_b"]);
    let whereabouts = Whereabouts { placements, ..Whereabouts::default() };
    let names = BTreeMap::from([(project("prj_shop"), "shop".to_owned())]);
    let minutes = Minutes { rows, names, ..Minutes::default() };
    add_loads(&mut pool, records, &whereabouts, &minutes, &ScalingPolicy::default(), now());
    pool
}

#[test]
fn reads_each_servers_cpu_and_each_apps_minutes_wherever_it_ran() {
    let shop = project("prj_shop");
    let rows = vec![
        (shop.clone(), row("rev_1", "srv_b", 0, 40, 30_000, Some(100))),
        (shop.clone(), row("rev_1", "srv_b", 13, 50, 20_000, Some(200))),
        (shop.clone(), row("rev_2", "srv_a", 13, 70, 90_000, Some(300))),
        (shop, row("rev_2", "srv_a", 14, 80, 10_000, Some(400))),
        (project("prj_blog"), row("rev_9", "srv_a", 14, 5, 1_000, Some(50))),
    ];
    let placements = vec![
        placed("prj_shop", EnvTarget::Production, "srv_a"),
        placed("prj_blog", EnvTarget::Preview, "srv_a"),
    ];
    let pool = read(rows, placements, &[record("srv_a", Some(2)), record("srv_b", Some(4))]);
    let [a, b] = loads(&pool).try_into().unwrap();
    assert_eq!(a.cpus, Some(2));
    assert_eq!(a.cpu_ms, [vec![Some(0); 13], vec![Some(300), Some(450)]].concat());
    assert_eq!(b.cpu_ms, [vec![Some(100)], vec![Some(0); 12], vec![Some(200), Some(0)]].concat());
    let shop = &a.apps[0];
    assert_eq!(shop.name, "shop's production");
    assert_eq!(shop.requests, [vec![40], vec![0; 12], vec![120, 80]].concat(), "both servers, both deploys");
    assert_eq!(
        shop.p95_us,
        [vec![30_000], vec![0; 12], vec![90_000, 10_000]].concat(),
        "the slower of each minute"
    );
    assert_eq!(shop.cpu_ms, 700, "its own on this server, over the last three minutes");
    assert_eq!((a.apps[1].name.as_str(), a.apps[1].cpu_ms), ("prj_blog's previews", 50));
    assert!(b.apps.is_empty());
}

#[test]
fn leaves_out_minutes_before_the_window_and_one_that_ended_too_lately_to_be_whole() {
    // 20 s past 10:00: 09:59 ended too lately for every agent to have sent its end, so the window is 09:44 to 09:58.
    let lately = Timestamp::from_millis(NOW - 20_000);
    let first = window_start(&ScalingPolicy::default(), lately);
    let at = |minute: u64| MetricRow { minute, ..row("rev_1", "srv_a", 0, 1, 1, Some(7)) };
    let rows = [first - MINUTE_MS, first, first + 14 * MINUTE_MS, first + 15 * MINUTE_MS];
    let rows: Vec<(ProjectId, MetricRow)> = rows.into_iter().map(|m| (project("prj_shop"), at(m))).collect();
    assert_eq!(first + 15 * MINUTE_MS, NOW - 40_000 - MINUTE_MS, "09:59");
    let mut pool = pool(&["srv_a"]);
    let whereabouts = Whereabouts {
        placements: vec![placed("prj_shop", EnvTarget::Production, "srv_a")],
        ..Whereabouts::default()
    };
    let minutes = Minutes { rows, ..Minutes::default() };
    add_loads(
        &mut pool,
        &[record("srv_a", Some(2))],
        &whereabouts,
        &minutes,
        &ScalingPolicy::default(),
        lately,
    );
    let load = &pool.servers[0].load;
    assert_eq!(load.cpu_ms, [vec![Some(7)], vec![Some(0); 13], vec![Some(7)]].concat());
    assert_eq!(load.apps[0].requests, [vec![1], vec![0; 13], vec![1]].concat());
}

#[test]
fn a_minute_whose_apps_could_not_tell_their_cpu_or_a_router_down_is_not_known() {
    let shop = project("prj_shop");
    let rows = vec![(shop, row("rev_1", "srv_a", 14, 10, 1_000, None))];
    let mut down = record("srv_b", Some(2));
    down.router_down = true;
    let pool =
        read(rows, vec![placed("prj_shop", EnvTarget::Production, "srv_a")], &[record("srv_a", None), down]);
    let [a, b] = loads(&pool).try_into().unwrap();
    assert_eq!(a.cpus, None);
    assert_eq!(a.cpu_ms.last(), Some(&None), "its app answered, and could not tell its CPU");
    assert_eq!(a.cpu_ms.first(), Some(&Some(0)), "nothing sent: nothing ran");
    assert_eq!(b.cpu_ms, vec![None; 15], "its router is down, so its minutes are not sent");
}

#[test]
fn tells_a_projects_production_from_its_previews_by_each_revisions_environment() {
    let shop = project("prj_shop");
    let placements = vec![
        placed("prj_shop", EnvTarget::Production, "srv_a"),
        placed("prj_shop", EnvTarget::Preview, "srv_b"),
    ];
    assert_eq!(both_placed(&placements), std::slice::from_ref(&shop));
    let mut pool = pool(&["srv_a", "srv_b"]);
    let whereabouts = Whereabouts { placements, ..Whereabouts::default() };
    let apps = BTreeMap::from([
        ("rev_1".to_owned(), vec![EnvTarget::Production]),
        ("rev_2".to_owned(), vec![EnvTarget::Preview]),
    ]);
    let rows = vec![
        (shop.clone(), row("rev_1", "srv_a", 14, 10, 1, Some(1))),
        (shop.clone(), row("rev_2", "srv_b", 14, 3, 1, Some(1))),
        (shop, row("rev_3", "srv_b", 14, 99, 1, Some(1))),
    ];
    let minutes = Minutes { rows, apps, ..Minutes::default() };
    let records = [record("srv_a", Some(2)), record("srv_b", Some(2))];
    add_loads(&mut pool, &records, &whereabouts, &minutes, &ScalingPolicy::default(), now());
    let [a, b] = loads(&pool).try_into().unwrap();
    assert_eq!(a.apps[0].requests.last(), Some(&10));
    assert_eq!(b.apps[0].requests.last(), Some(&3), "a revision whose environment is not known is left out");
}

/// A revision's row that did not read back leaves its minutes no one's app, but they ran on their server all the same:
/// left out of it too, they made a busy server look idle, to be given more apps or emptied (#1489).
#[test]
fn a_minute_of_no_known_app_is_its_servers_all_the_same() {
    let shop = project("prj_shop");
    let placements = vec![
        placed("prj_shop", EnvTarget::Production, "srv_a"),
        placed("prj_shop", EnvTarget::Preview, "srv_b"),
    ];
    let rows = vec![
        (shop.clone(), row("rev_1", "srv_a", 14, 10, 1_000, Some(100))),
        (shop.clone(), row("rev_lost", "srv_a", 13, 99, 9_000, Some(500))),
        (shop.clone(), row("rev_lost", "srv_a", 14, 99, 9_000, Some(600))),
        (shop, row("rev_lost", "srv_b", 14, 99, 9_000, None)),
    ];
    let apps = BTreeMap::from([("rev_1".to_owned(), vec![EnvTarget::Production])]);
    let minutes = Minutes { rows, apps, ..Minutes::default() };
    let mut pool = pool(&["srv_a", "srv_b"]);
    let whereabouts = Whereabouts { placements, ..Whereabouts::default() };
    let records = [record("srv_a", Some(2)), record("srv_b", Some(2))];
    add_loads(&mut pool, &records, &whereabouts, &minutes, &ScalingPolicy::default(), now());
    let [a, b] = loads(&pool).try_into().unwrap();
    assert_eq!(a.cpu_ms, [vec![Some(0); 13], vec![Some(500), Some(700)]].concat());
    assert_eq!(b.cpu_ms, [vec![Some(0); 14], vec![None]].concat(), "it ran, and could not tell its CPU");
    let did = |app: &AppLoad| (app.requests.last().copied(), app.p95_us.last().copied(), app.cpu_ms);
    assert_eq!(
        did(&a.apps[0]),
        (Some(10), Some(1_000), 100),
        "production's own, and nothing of the lost one"
    );
    assert_eq!(did(&b.apps[0]), (Some(0), Some(0), 0));
}

/// A promoted preview is production's app on production's server, and on one its production spreads to or moved off, and
/// the previews' on theirs. Read as a preview wherever it ran, it left production's server looking idle however busy.
#[test]
fn a_promoted_previews_minutes_are_productions_but_on_the_previews_own_server() {
    let shop = project("prj_shop");
    let placements = vec![
        placed("prj_shop", EnvTarget::Production, "srv_a"),
        placed("prj_shop", EnvTarget::Preview, "srv_b"),
    ];
    let apps = BTreeMap::from([("rev_1".to_owned(), vec![EnvTarget::Preview, EnvTarget::Production])]);
    let ran = [("srv_a", 40, 900), ("srv_b", 3, 7), ("srv_left", 2, 5)];
    let rows = ran.map(|(server, asked, cpu)| (shop.clone(), row("rev_1", server, 14, asked, 1, Some(cpu))));
    let minutes = Minutes { rows: rows.to_vec(), apps, ..Minutes::default() };
    let mut pool = pool(&["srv_a", "srv_b"]);
    let whereabouts = Whereabouts { placements, ..Whereabouts::default() };
    let records = [record("srv_a", Some(2)), record("srv_b", Some(2))];
    add_loads(&mut pool, &records, &whereabouts, &minutes, &ScalingPolicy::default(), now());
    let [a, b] = loads(&pool).try_into().unwrap();
    assert_eq!((a.apps[0].environment, a.apps[0].cpu_ms), (EnvTarget::Production, 900));
    assert_eq!(a.apps[0].requests.last(), Some(&42), "with those of the server it moved off");
    assert_eq!((b.apps[0].environment, b.apps[0].cpu_ms), (EnvTarget::Preview, 7));
    assert_eq!(b.apps[0].requests.last(), Some(&3));
}

#[test]
fn moves_no_production_a_custom_domain_pins_nor_an_app_already_moving() {
    let placements = vec![
        placed("prj_shop", EnvTarget::Production, "srv_a"),
        placed("prj_shop", EnvTarget::Preview, "srv_a"),
        placed("prj_blog", EnvTarget::Production, "srv_a"),
    ];
    let pinned =
        BTreeMap::from([(project("prj_shop"), vec![CustomDomain::parse("shop.example.com", &[]).unwrap()])]);
    let moving = vec![Move {
        id: MoveId::parse("mov_1").unwrap(),
        team: TeamId::first(),
        project: project("prj_blog"),
        environment: EnvTarget::Production,
        from: server_id("srv_a"),
        to: server_id("srv_b"),
        memory_mb: 512,
        phase: MovePhase::Staged,
        cause: MoveCause::Autoscaler,
        booked_at: now(),
        changed_at: now(),
        names_at: None,
        led_at: None,
        why: None,
    }];
    let whereabouts = Whereabouts { placements, moving, pinned, ..Whereabouts::default() };
    let mut pool = pool(&["srv_a"]);
    add_loads(
        &mut pool,
        &[record("srv_a", Some(2))],
        &whereabouts,
        &Minutes::default(),
        &ScalingPolicy::default(),
        now(),
    );
    let movable: Vec<bool> = pool.servers[0].load.apps.iter().map(|a| a.movable).collect();
    assert_eq!(movable, [false, true, false]);
    // A pinned production spreads, its home sending on what it cannot serve (decision 0178); previews never do.
    let may_spread: Vec<bool> = pool.servers[0].load.apps.iter().map(|a| a.may_spread).collect();
    assert_eq!(may_spread, [true, false, false]);
}

/// A spread is one of its server's apps, with the room it holds and the CPU it used there, never moved (decision
/// 0178); a private production never spreads.
#[test]
fn reads_each_spread_as_an_app_of_its_server_and_spreads_no_private_production() {
    let shop = project("prj_shop");
    let spread = Spread {
        team: TeamId::first(),
        project: shop.clone(),
        server: server_id("srv_b"),
        memory_mb: 768,
        phase: SpreadPhase::Serving,
        made_at: now(),
        left_at: None,
    };
    let rows = vec![
        (shop.clone(), row("rev_1", "srv_a", 14, 30, 1_000, Some(300))),
        (shop.clone(), row("rev_1", "srv_b", 14, 20, 1_000, Some(200))),
    ];
    let whereabouts = Whereabouts {
        placements: vec![
            placed("prj_shop", EnvTarget::Production, "srv_a"),
            placed("prj_blog", EnvTarget::Production, "srv_b"),
        ],
        spreads: vec![spread],
        ..Whereabouts::default()
    };
    let records = [record("srv_a", Some(2)), record("srv_b", Some(2))];
    let names = BTreeMap::from([(shop, "shop".to_owned())]);
    let spread_nowhere = BTreeSet::from([project("prj_blog")]);
    let minutes = Minutes { rows, names, spread_nowhere, ..Minutes::default() };
    let mut pool = pool(&["srv_a", "srv_b"]);
    add_loads(&mut pool, &records, &whereabouts, &minutes, &ScalingPolicy::default(), now());
    let [a, b] = loads(&pool).try_into().unwrap();
    let line = |app: &AppLoad| {
        (app.name.clone(), app.memory_mb, app.cpu_ms, app.spread, app.movable, app.may_spread)
    };
    assert_eq!(line(&a.apps[0]), ("shop's production".to_owned(), 512, 300, false, true, true));
    let lines: Vec<_> = b.apps.iter().map(line).collect();
    assert_eq!(
        lines,
        [
            ("prj_blog's production".to_owned(), 512, 0, false, true, false),
            ("shop's production".to_owned(), 768, 200, true, false, true),
        ]
    );
    assert_eq!(b.apps[1].requests.last(), Some(&50), "its requests are its production's, wherever they ran");
}

#[test]
fn reads_nothing_of_a_server_still_booting() {
    let mut pool = pool(&["srv_a"]);
    pool.servers[0].state = PoolState::Provisioning;
    add_loads(&mut pool, &[], &Whereabouts::default(), &Minutes::default(), &ScalingPolicy::default(), now());
    assert_eq!(pool.servers[0].load, ServerLoad::default());
}
