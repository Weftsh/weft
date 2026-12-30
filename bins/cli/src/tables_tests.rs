//! `weft servers list` as people read it: each server's state, memory and apps, and under it what moves onto or off
//! it and what it still forwards; and `weft deployments list`'s failed builds.

use weft_contracts::{DeploymentStatus, DeploymentView, DomainRecord, DomainView, MoveView, ServerView};

use super::{live, servers};

fn deployments(list: &[DeploymentView]) -> String {
    let of = crate::over_memory::ListOf { project: "shop".to_owned(), production_branch: None, now: 0 };
    super::deployments(&of, list)
}

#[test]
fn shows_each_server_with_how_long_ago_it_called() {
    let server = |id: &str, status: &str, last_seen: u64| ServerView {
        id: id.to_owned(),
        agent_version: "0.1.0".to_owned(),
        status: status.to_owned(),
        host: None,
        first_seen: 0,
        last_seen,
        memory_mb: None,
        address: None,
        reserved_mb: 0,
        apps: Vec::new(),
        labels: Vec::new(),
        add_key: None,
        install_command: None,
        ssh_key: None,
        keeps_ssh_key: None,
        moving: Vec::new(),
        forwards: Vec::new(),
        states: None,
        hygiene: None,
        weft_logs: false,
        router_version: None,
        room: None,
        runs_services: false,
        timeline: None,
    };
    let printed = servers(&[server("srv_1", "online", 95_000), server("srv_2", "offline", 40_000)], 100_000);
    assert_eq!(
        printed,
        "ID     AGENT  STATUS   LAST SEEN\nsrv_1  0.1.0  online   5s ago\nsrv_2  0.1.0  offline  1m ago"
    );
    // A server removed before its agent ever called was never seen, not seen at the epoch.
    let mut buried = server("srv_3", "removed", 0);
    buried.agent_version = "-".to_owned();
    let printed = servers(&[buried], 1_764_806_400_000);
    assert_eq!(printed, "ID     AGENT  STATUS   LAST SEEN\nsrv_3  -      removed  never");
    let mut busy = server("srv_1", "online", 95_000);
    (busy.memory_mb, busy.reserved_mb) = (Some(3936), 768);
    busy.apps = vec!["shop".to_owned(), "shop previews".to_owned()];
    let mut idle = server("srv_2", "online", 95_000);
    idle.memory_mb = Some(1983);
    idle.labels = vec!["preview".to_owned()];
    let printed = servers(&[busy, idle], 100_000);
    assert_eq!(
        printed,
        "ID     AGENT  STATUS  LAST SEEN  MEMORY\nsrv_1  0.1.0  online  5s ago     768/3936 MB\n    shop, shop previews\nsrv_2  0.1.0  online  5s ago     0/1983 MB\n    takes preview"
    );
}

#[test]
fn says_under_each_server_what_moves_onto_or_off_it_and_what_it_still_forwards() {
    let server = |id: &str, address: &str| ServerView {
        id: id.to_owned(),
        agent_version: "0.1.0".to_owned(),
        status: "online".to_owned(),
        host: None,
        first_seen: 0,
        last_seen: 95_000,
        memory_mb: Some(4096),
        address: Some(address.to_owned()),
        reserved_mb: 512,
        apps: vec!["blog".to_owned()],
        labels: Vec::new(),
        add_key: None,
        install_command: None,
        ssh_key: None,
        keeps_ssh_key: None,
        moving: Vec::new(),
        forwards: Vec::new(),
        states: None,
        hygiene: None,
        weft_logs: false,
        router_version: None,
        room: None,
        runs_services: false,
        timeline: None,
    };
    let moving = |phase: &str| MoveView {
        id: "mov_1".to_owned(),
        app: "shop".to_owned(),
        from: "srv_1".to_owned(),
        to: "srv_2".to_owned(),
        phase: phase.to_owned(),
    };
    let mut leaving = server("srv_1", "203.0.113.1");
    leaving.status = "draining".to_owned();
    leaving.moving = vec![moving("booked")];
    leaving.forwards = vec![DomainView {
        domain: "blog.example".to_owned(),
        url: "https://blog.example".to_owned(),
        records: vec![DomainRecord {
            kind: "A".to_owned(),
            name: "@".to_owned(),
            zone: "blog.example".to_owned(),
            value: "203.0.113.2".to_owned(),
        }],
        status: None,
        status_detail: None,
    }];
    let mut arriving = server("srv_2", "203.0.113.2");
    arriving.moving = vec![moving("booked")];
    let printed = servers(&[leaving, arriving], 100_000);
    assert_eq!(
        printed,
        "ID     AGENT  STATUS    LAST SEEN  ADDRESS      MEMORY\n\
         srv_1  0.1.0  draining  5s ago     203.0.113.1  512/4096 MB\n    blog\n\
         \x20   moving shop from srv_1 to srv_2: srv_2 is getting its build\n\
         \x20   forwards blog.example until its A record points at 203.0.113.2\n\
         srv_2  0.1.0  online    5s ago     203.0.113.2  512/4096 MB\n    blog\n\
         \x20   moving shop from srv_1 to srv_2: srv_2 is getting its build"
    );
    let mut later = server("srv_1", "203.0.113.1");
    for (phase, now) in [
        ("staged", "srv_1 is handing it over"),
        ("switched", "srv_2 is starting it"),
        ("started", "srv_1 forwards its requests until its names point at srv_2"),
    ] {
        later.moving = vec![moving(phase)];
        let printed = servers(std::slice::from_ref(&later), 100_000);
        assert!(printed.ends_with(&format!("moving shop from srv_1 to srv_2: {now}")), "{printed}");
    }
}

#[test]
fn shows_where_each_server_is_once_one_says() {
    let server = |id: &str, address: Option<&str>| ServerView {
        id: id.to_owned(),
        agent_version: "0.1.0".to_owned(),
        status: "online".to_owned(),
        host: None,
        first_seen: 0,
        last_seen: 95_000,
        memory_mb: Some(1983),
        address: address.map(str::to_owned),
        reserved_mb: 0,
        apps: Vec::new(),
        labels: Vec::new(),
        add_key: None,
        install_command: None,
        ssh_key: None,
        keeps_ssh_key: None,
        moving: Vec::new(),
        forwards: Vec::new(),
        states: None,
        hygiene: None,
        weft_logs: false,
        router_version: None,
        room: None,
        runs_services: false,
        timeline: None,
    };
    let printed = servers(&[server("srv_1", Some("203.0.113.7")), server("srv_2", None)], 100_000);
    assert_eq!(
        printed,
        "ID     AGENT  STATUS  LAST SEEN  ADDRESS      MEMORY\nsrv_1  0.1.0  online  5s ago     203.0.113.7  0/1983 MB\nsrv_2  0.1.0  online  5s ago                  0/1983 MB"
    );
}

#[test]
fn a_failed_build_shows_the_last_line_of_its_output_and_the_build_server_it_failed_on() {
    let failed = |error: &str| -> weft_contracts::DeploymentView {
        serde_json::from_value(serde_json::json!({
            "id": "rev_1", "branch": "main", "status": "failed", "error": error, "production": false,
            "url": "https://main--shop.preview.weft.test", "created_at": 0
        }))
        .unwrap()
    };
    let here = deployments(&[failed("`npm run build` exited with 1:\nnpm ERR! missing script\n\n")]);
    assert!(here.ends_with("\n    npm ERR! missing script"), "{here}");
    let there =
        deployments(&[failed("built on srv_b: `npm run build` exited with 1:\nnpm ERR! missing script")]);
    assert!(there.ends_with("\n    built on srv_b: npm ERR! missing script"), "{there}");
    let quiet =
        deployments(&[failed("built on srv_b: the build server stopped responding on every attempt")]);
    assert!(
        quiet.ends_with("\n    built on srv_b: the build server stopped responding on every attempt"),
        "{quiet}"
    );
}

#[test]
fn says_under_each_server_how_many_of_its_apps_sleep_and_how_many_more_fit() {
    let server = |id: &str| -> ServerView {
        serde_json::from_value(serde_json::json!({
            "id": id, "agent_version": "0.1.0", "status": "online", "first_seen": 0, "last_seen": 95_000,
            "memory_mb": 2048, "reserved_mb": 256, "apps": ["shop previews"]
        }))
        .unwrap()
    };
    let mut sleeping = server("srv_1");
    sleeping.states = Some(weft_contracts::StatesView { frozen: 1, ..Default::default() });
    sleeping.room = Some(weft_contracts::RoomView {
        productions: 3,
        previews: 7,
        free_mb: Some(1792),
        takes_memory: true,
    });
    let mut full = server("srv_2");
    full.room = Some(weft_contracts::RoomView {
        productions: 0,
        previews: 0,
        free_mb: Some(127),
        takes_memory: true,
    });
    let printed = servers(&[sleeping, full], 100_000);
    assert!(
        printed.contains(
            "\n    shop previews; 1 frozen; 1,792 MB free: room for 3 more productions (512 MB each) or 7 more projects' \
             previews (256 MB each)\n"
        ),
        "{printed}"
    );
    assert!(printed.ends_with("\n    shop previews; full: new apps wait for another server"), "{printed}");
}

/// The command that takes the key off is on a line of its own, after what else is said of the server.
#[test]
fn says_under_each_server_whether_weft_holds_a_key_to_it_and_keeps_it() {
    let under = |more: serde_json::Value| -> Vec<String> {
        let mut server = serde_json::json!({
            "id": "srv_1", "agent_version": "0.1.0", "status": "online", "first_seen": 0, "last_seen": 95_000,
            "apps": ["shop"]
        });
        server.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        let printed = servers(&[serde_json::from_value(server).unwrap()], 100_000);
        printed.lines().skip(2).map(str::to_owned).collect()
    };
    let kept = under(serde_json::json!({"ssh_key": "held", "keeps_ssh_key": true}));
    let line = "    Weft holds an SSH key and keeps it: `weft servers revoke-key srv_1` takes it off";
    assert_eq!(kept, ["    shop", line]);
    let held = under(serde_json::json!({"ssh_key": "held", "keeps_ssh_key": false}));
    assert_eq!(held, ["    shop", "    Weft holds an SSH key: `weft servers revoke-key srv_1` takes it off"]);
    assert_eq!(under(serde_json::json!({"ssh_key": "revoked"})), ["    shop; no SSH key"]);
    assert_eq!(under(serde_json::json!({})), ["    shop"], "made in a cloud");
    // Not installed yet: how to add the key is all there is to do with it.
    let waiting = under(serde_json::json!({
        "last_seen": 0, "apps": [], "add_key": "ssh root@203.0.113.10 ...", "ssh_key": "held", "keeps_ssh_key": true
    }));
    assert_eq!(waiting, ["    add its key: ssh root@203.0.113.10 ..."]);
}

#[test]
fn shows_what_each_deployments_app_is_doing_and_when_an_idle_one_freezes() {
    let ready = |app: serde_json::Value| -> weft_contracts::DeploymentView {
        serde_json::from_value(serde_json::json!({
            "id": "rev_1", "branch": "feature/login", "status": "ready", "production": false,
            "url": "https://feature-login--shop.preview.weft.test", "created_at": 0, "app": app
        }))
        .unwrap()
    };
    let idle = deployments(&[ready(serde_json::json!({
        "state": "idle", "server": "srv_1", "last_visit": 0, "freeze_after_seconds": 900, "freezes_in_seconds": 300
    }))]);
    assert!(idle.contains("  idle      https://"), "{idle}");
    assert!(idle.ends_with("\n    idle for 10 minutes: freezes in 5 unless someone opens it"), "{idle}");
    let due = deployments(&[ready(serde_json::json!({
        "state": "idle", "server": "srv_1", "freeze_after_seconds": 900, "freezes_in_seconds": 0
    }))]);
    assert!(due.ends_with("\n    idle for 15 minutes: freezes now unless someone opens it"), "{due}");
    let frozen = deployments(&[ready(serde_json::json!({"state": "frozen", "server": "srv_1"}))]);
    assert!(frozen.contains("  frozen    https://"), "{frozen}");
    assert!(frozen.ends_with("\n    frozen: the next visit wakes it"), "{frozen}");
    let running = deployments(&[ready(serde_json::json!({"state": "running", "server": "srv_1"}))]);
    assert!(running.contains("  running   https://") && !running.contains("\n    "), "{running}");
    let stopped = deployments(&[ready(serde_json::json!({
        "state": "failed", "server": "srv_1", "why": weft_domain::STOPPED_WHY
    }))]);
    assert!(stopped.contains("  failed    https://"), "{stopped}");
    assert!(stopped.ends_with(&format!("\n    {}", weft_domain::STOPPED_WHY)), "{stopped}");
    let unsaid = deployments(&[ready(serde_json::Value::Null)]);
    assert!(unsaid.contains("  ready     https://"), "{unsaid}");
}

#[test]
fn says_which_servers_a_spread_production_runs_on_its_home_first() {
    let production = |runs_on: serde_json::Value| -> String {
        deployments(&[serde_json::from_value(serde_json::json!({
            "id": "rev_1", "branch": "main", "status": "ready", "production": true,
            "url": "https://shop.weft.test", "created_at": 0, "runs_on": runs_on
        }))
        .unwrap()])
    };
    let both = production(serde_json::json!([
        {"server": "srv_1", "runs_as": "home"}, {"server": "srv_2", "runs_as": "serving"}
    ]));
    assert!(both.contains("\n    running on srv_1 and srv_2\n"), "{both}");
    let three = production(serde_json::json!([
        {"server": "srv_1", "runs_as": "home"}, {"server": "srv_2", "runs_as": "serving"},
        {"server": "srv_3", "runs_as": "starting"}, {"server": "srv_4", "runs_as": "leaving"}
    ]));
    assert!(three.contains("\n    running on srv_1 and srv_2; srv_3 starting, srv_4 leaving\n"), "{three}");
    let starting = production(serde_json::json!([
        {"server": "srv_1", "runs_as": "home"}, {"server": "srv_2", "runs_as": "starting"}
    ]));
    assert!(starting.contains("\n    running on srv_1; srv_2 starting\n"), "{starting}");
    let alone = production(serde_json::json!([]));
    assert!(!alone.contains("running on"), "{alone}");
}

#[test]
fn says_what_production_is_served_by_until_its_server_has_the_build() {
    let shown = |over: serde_json::Value| {
        let mut row = serde_json::json!({
            "id": "rev_2", "branch": "feature", "status": "ready", "production": true,
            "url": "https://shop.test", "created_at": 1
        });
        if !over.is_null() {
            row["moving_over"] = over;
        }
        serde_json::from_value::<DeploymentView>(row).unwrap()
    };
    assert_eq!(
        live("shop", &shown(serde_json::Value::Null)),
        "shop now serves rev_2 (feature)\n  url   https://shop.test"
    );
    assert_eq!(
        live("shop", &shown(serde_json::json!({"server": "srv_1"}))),
        "shop's production is now rev_2 (feature)\n  url   https://shop.test\n  srv_1 serves it once it has its build: `weft deployments list shop` says when"
    );
    let pointed = DeploymentView { switching: Some("srv_1".to_owned()), ..shown(serde_json::Value::Null) };
    assert_eq!(
        live("shop", &pointed),
        "shop's production is now rev_2 (feature)\n  url   https://shop.test\n  srv_1 moves over to it at once if it still has its build, and builds it again first if not: `weft deployments list shop` says which"
    );
    let building = DeploymentView {
        status: DeploymentStatus::Building,
        production: false,
        promoted_from: Some("rev_1".to_owned()),
        ..shown(serde_json::Value::Null)
    };
    assert_eq!(
        live("shop", &building),
        "building feature again as production's, with production's variables and key: rev_2\n  url   https://shop.test\n  shop serves what it served until that is ready: `weft deployments list shop` says when"
    );
    assert!(deployments(&[building]).contains("\n    production's build of rev_1, promoted"));
    let unbuilt = serde_json::json!({"server": "srv_1", "serves": "rev_1"});
    let listed = deployments(&[shown(unbuilt.clone())]);
    let line = "srv_1 has yet to build it; until it has, it goes on serving rev_1";
    assert!(listed.contains(&format!("https://shop.test\n    {line}\n")), "{listed}");
    let answered = live("shop", &shown(unbuilt));
    assert!(answered.ends_with(&format!("\n  {line}: `weft deployments list shop` says when")), "{answered}");
    let failed =
        serde_json::json!({"server": "srv_1", "serves": "rev_1", "failed": "`npm ci` exited with 1"});
    let listed = deployments(&[shown(failed)]);
    assert!(
        listed.contains("\n    srv_1 could not build it and tries again; until it can, it goes on serving rev_1\n    why: `npm ci` exited with 1\n"),
        "{listed}"
    );
}

#[test]
fn names_every_server_that_has_yet_to_build_what_production_points_at() {
    let both: DeploymentView = serde_json::from_value(serde_json::json!({
        "id": "rev_2", "branch": "main", "status": "ready", "production": true, "url": "https://shop.test",
        "created_at": 0, "moving_over": {"server": "srv_1", "serves": "rev_1"},
        "also_moving_over": [{"server": "srv_2", "serves": "rev_1"}]
    }))
    .unwrap();
    let line = |server| format!("{server} has yet to build it; until it has, it goes on serving rev_1");
    let listed = deployments(std::slice::from_ref(&both));
    assert!(listed.contains(&format!("\n    {}\n    {}\n", line("srv_1"), line("srv_2"))), "{listed}");
    let answered = live("shop", &both);
    let said = format!("\n  {}\n  {}: `weft deployments list shop` says when", line("srv_1"), line("srv_2"));
    assert!(answered.ends_with(&said), "{answered}");
}

#[test]
fn says_a_servers_router_runs_another_release_than_its_agent_only_where_it_does() {
    let row = |router: Option<&str>| {
        let server = serde_json::json!({
            "id": "srv_1", "agent_version": "0.1.9", "router_version": router, "status": "online", "first_seen": 0,
            "last_seen": 95_000,
        });
        servers(&[serde_json::from_value(server).unwrap()], 100_000)
    };
    assert!(row(Some("0.1.8")).ends_with("\n    router on 0.1.8"), "{}", row(Some("0.1.8")));
    for router in [Some("0.1.9"), None] {
        assert!(!row(router).contains("router"), "{}", row(router));
    }
}
