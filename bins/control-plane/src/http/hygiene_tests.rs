//! Server Hygiene & Patch Status agent route and servers.list surface (decision 0212).

use axum::http::{Method, StatusCode};
use serde_json::json;
use weft_domain::{AgentReport, ServerId, Standing, TeamId, Timestamp};
use weft_ports::ServerStore;

use super::tests::{TOKEN, agent, call, state};

#[tokio::test]
async fn keeps_a_hygiene_report_and_shows_it_on_servers_list() {
    let state = state();
    let server = ServerId::parse("srv_1").unwrap();
    let team = TeamId::first();
    state
        .servers
        .seen(&server, &team, &AgentReport::new("0.1.9", Some(1024)), Timestamp::from_millis(1_000))
        .await
        .unwrap();
    let app = crate::router(state);

    let (status, body) = agent(
        &app,
        "/v1/agent/hygiene",
        json!({
            "server": "srv_1",
            "hygiene": {
                "security_updates_pending": 2,
                "updates_pending": 5,
                "reboot_required": true,
                "unattended_upgrades": "active",
                "ssh_password_auth": false,
                "firewall_active": true,
                "tls_cert_expires_in_days": 60,
                "agent_version": "0.1.9",
                "runtime_version": "0.1.9"
            }
        }),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["kept"], true);

    let (status, list) = call(&app, Method::GET, "/v1/servers", None, Some(TOKEN)).await;
    assert_eq!(status, StatusCode::OK, "{list}");
    let srv = list.as_array().unwrap().iter().find(|s| s["id"] == "srv_1").expect("srv_1");
    assert_eq!(srv["hygiene"]["standing"], "attention");
    assert_eq!(srv["hygiene"]["security_updates_pending"], 2);
    assert_eq!(srv["hygiene"]["reboot_required"], true);
    assert_eq!(srv["hygiene"]["target_version"], "0.1.0");
    assert_eq!(srv["hygiene"]["version_drift"], true);
}

#[tokio::test]
async fn refuses_an_invalid_server_id_on_hygiene() {
    let app = super::tests::app();
    let (status, body) = agent(
        &app,
        "/v1/agent/hygiene",
        json!({
            "server": "Not A Server",
            "hygiene": { "reboot_required": false, "unattended_upgrades": "unknown" }
        }),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
}

#[tokio::test]
async fn a_clean_report_stands_ok_without_version_drift() {
    let state = state();
    let server = ServerId::parse("srv_1").unwrap();
    let team = TeamId::first();
    state
        .servers
        .seen(&server, &team, &AgentReport::new("0.1.0", Some(1024)), Timestamp::from_millis(1_000))
        .await
        .unwrap();
    let app = crate::router(state);
    agent(
        &app,
        "/v1/agent/hygiene",
        json!({
            "server": "srv_1",
            "hygiene": {
                "security_updates_pending": 0,
                "updates_pending": 0,
                "reboot_required": false,
                "unattended_upgrades": "active",
                "ssh_password_auth": false,
                "firewall_active": true,
                "tls_cert_expires_in_days": 60,
                "agent_version": "0.1.0",
                "runtime_version": "0.1.0"
            }
        }),
    )
    .await;
    let (_, list) = call(&app, Method::GET, "/v1/servers", None, Some(TOKEN)).await;
    let srv = list.as_array().unwrap().iter().find(|s| s["id"] == "srv_1").unwrap();
    assert_eq!(srv["hygiene"]["standing"], "ok");
    assert_eq!(srv["hygiene"]["version_drift"], false);
    assert_eq!(srv["hygiene"]["summary"], "0 security updates");
    assert!(srv["hygiene"].get("unknown").is_none(), "{list}");
}

#[tokio::test]
async fn a_report_that_could_not_read_every_check_names_them_in_the_list_and_in_diagnose() {
    let state = state();
    let (server, team) = (ServerId::parse("srv_1").unwrap(), TeamId::first());
    state
        .servers
        .seen(&server, &team, &AgentReport::new("0.1.0", Some(1024)), Timestamp::from_millis(1_000))
        .await
        .unwrap();
    let app = crate::router(state);
    // What an agent from before this said of a Debian server: no update-notifier, and all it could read is well.
    let debian = json!({
        "server": "srv_1",
        "hygiene": {
            "reboot_required": false, "unattended_upgrades": "active", "ssh_password_auth": false,
            "tls_cert_expires_in_days": 60, "agent_version": "0.1.0"
        }
    });
    let (status, body) = agent(&app, "/v1/agent/hygiene", debian).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (_, list) = call(&app, Method::GET, "/v1/servers", None, Some(TOKEN)).await;
    let (_, diagnosis) = call(&app, Method::GET, "/v1/servers/srv_1/diagnose", None, Some(TOKEN)).await;
    for hygiene in [&list[0]["hygiene"], &diagnosis["server"]["hygiene"]] {
        assert_eq!(hygiene["standing"], "unknown", "{hygiene}");
        assert_eq!(hygiene["unknown"], json!(["security_updates_pending", "firewall_active"]));
        assert_eq!(hygiene["summary"], "patch status and firewall not known");
    }
}

/// The words a server says of itself are shown to everyone who reads it, in a terminal too, and whoever has its key
/// writes them.
#[tokio::test]
async fn keeps_a_servers_words_cut_to_a_line_a_person_reads() {
    let app = crate::router(state());
    let forged = format!("0.1.9\u{1b}[2K\r\nsrv_2  online{}", "!".repeat(100_000));
    let hello = json!({ "server": "srv_1", "version": forged });
    let (status, body) = agent(&app, "/v1/agent/claim", hello).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let hygiene = json!({
        "server": "srv_1",
        "hygiene": {
            "reboot_required": false, "unattended_upgrades": forged, "agent_version": forged,
            "runtime_version": forged, "cve_summary": { "source": forged, "findings": 1, "note": forged }
        }
    });
    let (status, body) = agent(&app, "/v1/agent/hygiene", hygiene).await;
    assert_eq!(status, StatusCode::OK, "{body}");

    let (_, shown) = call(&app, Method::GET, "/v1/servers/srv_1/diagnose", None, Some(TOKEN)).await;
    let (server, hygiene) = (&shown["server"], &shown["server"]["hygiene"]);
    for (said, most) in [
        (&server["agent_version"], 64),
        (&hygiene["agent_version"], 64),
        (&hygiene["runtime_version"], 64),
        (&hygiene["cve_summary"]["source"], 32),
        (&hygiene["cve_summary"]["note"], 300),
    ] {
        let said = said.as_str().unwrap_or_else(|| panic!("nothing said in {shown:.2000}"));
        assert!(said.starts_with("0.1.9 [2K  srv_2  online"), "{said:.80}");
        assert!(said.chars().count() <= most && !said.chars().any(char::is_control), "{said:.80}");
    }
}

#[tokio::test]
async fn a_stale_hygiene_report_is_omitted_from_servers_list() {
    use std::sync::Arc;
    use std::time::Duration;
    use weft_adapter_fakes::ManualClock;
    use weft_domain::HYGIENE_FRESH_MS;

    let mut state = state();
    let clock = Arc::new(ManualClock::at(1_000));
    state.clock = clock.clone();
    let server = ServerId::parse("srv_1").unwrap();
    let team = TeamId::first();
    state
        .servers
        .seen(&server, &team, &AgentReport::new("0.1.0", Some(1024)), Timestamp::from_millis(1_000))
        .await
        .unwrap();
    let app = crate::router(state);
    agent(
        &app,
        "/v1/agent/hygiene",
        json!({
            "server": "srv_1",
            "hygiene": {
                "security_updates_pending": 1,
                "reboot_required": false,
                "unattended_upgrades": "active",
                "ssh_password_auth": false,
                "firewall_active": true
            }
        }),
    )
    .await;
    let (_, list) = call(&app, Method::GET, "/v1/servers", None, Some(TOKEN)).await;
    let srv = list.as_array().unwrap().iter().find(|s| s["id"] == "srv_1").unwrap();
    assert!(srv.get("hygiene").is_some(), "{list}");
    clock.advance(Duration::from_millis(HYGIENE_FRESH_MS + 1));
    let (_, list) = call(&app, Method::GET, "/v1/servers", None, Some(TOKEN)).await;
    let srv = list.as_array().unwrap().iter().find(|s| s["id"] == "srv_1").unwrap();
    assert!(srv.get("hygiene").is_none(), "stale hygiene must leave servers.list: {list}");
}

#[tokio::test]
async fn another_teams_hygiene_stays_off_this_teams_servers_list() {
    use weft_domain::{ServerHygiene, UnattendedStanding};
    use weft_ports::HygieneStore;

    let state = state();
    let server = ServerId::parse("srv_1").unwrap();
    let team = TeamId::first();
    state
        .servers
        .seen(&server, &team, &AgentReport::new("0.1.0", Some(1024)), Timestamp::from_millis(1_000))
        .await
        .unwrap();
    let other = TeamId::parse("team_other").unwrap();
    state
        .hygiene
        .record(
            &other,
            ServerHygiene {
                server: server.clone(),
                at: Timestamp::from_millis(1_000),
                security_updates_pending: Some(99),
                updates_pending: Some(99),
                reboot_required: true,
                unattended_upgrades: UnattendedStanding::Inactive,
                ssh_password_auth: Some(true),
                ssh_guard: None,
                firewall_active: Some(false),
                tls_cert_expires_in_days: Some(1),
                disk: None,
                agent_version: None,
                runtime_version: None,
                target_version: None,
                version_drift: false,
                cve_summary: None,
            },
        )
        .await
        .unwrap();
    let app = crate::router(state);
    let (_, list) = call(&app, Method::GET, "/v1/servers", None, Some(TOKEN)).await;
    let srv = list.as_array().unwrap().iter().find(|s| s["id"] == "srv_1").unwrap();
    assert!(srv.get("hygiene").is_none(), "another team's hygiene must not surface: {list}");
}

#[tokio::test]
async fn a_removed_server_shows_nothing_it_said() {
    let state = state();
    let app = crate::router(state.clone());
    let server = ServerId::parse("srv_1").unwrap();
    let hello = json!({"server": "srv_1", "version": "0.1.0", "memory_mb": 2048});
    agent(&app, "/v1/agent/claim", hello).await;
    let well = json!({"reboot_required": false, "unattended_upgrades": "active", "security_updates_pending": 0,
                      "ssh_password_auth": false, "firewall_active": true});
    agent(&app, "/v1/agent/hygiene", json!({"server": "srv_1", "hygiene": well})).await;
    let tls = json!([{"host": "shop.example.com", "state": "refused", "detail": "no answer"}]);
    agent(&app, "/v1/agent/apps", json!({"server": "srv_1", "apps": [], "tls": tls})).await;
    let shown = async || call(&app, Method::GET, "/v1/servers/srv_1/diagnose", None, Some(TOKEN)).await.1;
    let before = shown().await;
    assert_eq!(before["server"]["hygiene"]["standing"], "ok", "{before}");
    assert_eq!(before["tls"][0]["host"], "shop.example.com");
    let (active, draining) = (Standing::Active, Standing::Draining);
    assert!(state.servers.stand(&server, active, draining, false).await.unwrap());
    assert!(state.servers.retire(&server).await.unwrap());
    let after = shown().await;
    assert_eq!(after["server"]["status"], "removed");
    assert!(after["server"].get("hygiene").is_none(), "{after}");
    assert!(after.get("tls").and_then(|tls| tls.as_array()).is_none_or(Vec::is_empty), "{after}");
}

async fn shown_with_disk(disk: serde_json::Value) -> serde_json::Value {
    shown_with("disk", disk).await
}

/// A server on which every other check is well says `value` in `field`, or nothing of it where that is null; what
/// `servers.list` and `servers.diagnose` then show of its hygiene, which is the same.
async fn shown_with(field: &str, value: serde_json::Value) -> serde_json::Value {
    let app = crate::router(state());
    agent(&app, "/v1/agent/claim", json!({"server": "srv_1", "version": "0.1.0"})).await;
    let mut said = json!({"reboot_required": false, "unattended_upgrades": "active", "security_updates_pending": 0,
                          "ssh_password_auth": false, "firewall_active": true});
    if !value.is_null() {
        said[field] = value;
    }
    let (status, body) = agent(&app, "/v1/agent/hygiene", json!({"server": "srv_1", "hygiene": said})).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (_, list) = call(&app, Method::GET, "/v1/servers", None, Some(TOKEN)).await;
    let (_, diagnosis) = call(&app, Method::GET, "/v1/servers/srv_1/diagnose", None, Some(TOKEN)).await;
    assert_eq!(list[0]["hygiene"], diagnosis["server"]["hygiene"]);
    list[0]["hygiene"].clone()
}

#[tokio::test]
async fn shows_how_full_a_servers_disk_is_as_it_reported_it() {
    let disk = json!({"space_used_percent": 84, "files_used_percent": 7, "keeps_free_percent": 10});
    let shown = shown_with_disk(disk.clone()).await;
    assert_eq!(shown["disk"], disk);
    assert_eq!(shown["standing"], "attention");
    assert_eq!(shown["summary"], "0 security updates, disk 84% full");

    let btrfs = json!({"space_used_percent": 43, "keeps_free_percent": 10});
    let shown = shown_with_disk(btrfs.clone()).await;
    assert_eq!(
        (&shown["disk"], &shown["standing"]),
        (&btrfs, &json!("ok")),
        "no inodes counted, and room left"
    );
}

#[tokio::test]
async fn takes_a_report_that_says_nothing_of_the_disk_and_shows_none() {
    let shown = shown_with_disk(serde_json::Value::Null).await;
    assert_eq!((&shown["standing"], &shown["summary"]), (&json!("ok"), &json!("0 security updates")));
    assert!(shown.get("disk").is_none() && shown.get("unknown").is_none(), "{shown}");
}

#[tokio::test]
async fn never_shows_a_percent_above_a_hundred() {
    let disk = json!({"space_used_percent": 4_000, "files_used_percent": 101, "keeps_free_percent": 10});
    let shown = shown_with_disk(disk).await;
    assert_eq!(shown["summary"], "0 security updates, disk 100% full, 100% of the disk's inodes used");
    let cut = json!({"space_used_percent": 100, "files_used_percent": 100, "keeps_free_percent": 10});
    assert_eq!(shown["disk"], cut);
}

#[tokio::test]
async fn shows_whether_ssh_guessing_is_blocked_only_where_the_server_said_so() {
    for guard in [json!({"on": true, "blocked": 3}), json!({"on": false, "blocked": 0})] {
        let shown = shown_with("ssh_guard", guard.clone()).await;
        assert_eq!((&shown["ssh_guard"], &shown["standing"]), (&guard, &json!("ok")), "{shown}");
    }
    let silent = shown_with("ssh_guard", serde_json::Value::Null).await;
    assert_eq!(silent["standing"], "ok");
    assert!(silent.get("ssh_guard").is_none() && silent.get("unknown").is_none(), "{silent}");
}
