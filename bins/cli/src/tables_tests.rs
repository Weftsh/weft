//! `weft servers list` as people read it: each server's state, memory and apps, and under it what moves onto or off
//! it and what it still forwards; and `weft deployments list`'s failed builds.

use weft_contracts::{DomainRecord, DomainView, MoveView, ServerView};

use super::{deployments, servers};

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
        ssh_key: None,
        moving: Vec::new(),
        forwards: Vec::new(),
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
        ssh_key: None,
        moving: Vec::new(),
        forwards: Vec::new(),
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
        ssh_key: None,
        moving: Vec::new(),
        forwards: Vec::new(),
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
