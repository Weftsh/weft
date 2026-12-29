//! `servers.feature` Server Hygiene & Patch Status (decision 0212): the scenario's agent reports posture through
//! `POST /v1/agent/hygiene`. You own your server's security; these checks are informational.

use cucumber::{given, then};
use serde_json::json;

use super::placement::agent_call;
use super::projects::weft;
use crate::world::{TOKEN, Weft};

#[given("the server reports 2 pending security updates and reboot required")]
async fn reports_hygiene_needing_attention(world: &mut Weft) {
    agent_call(
        world,
        "POST",
        "/v1/agent/hygiene".to_owned(),
        Some(json!({
            "server": "srv_1",
            "hygiene": {
                "security_updates_pending": 2,
                "updates_pending": 3,
                "reboot_required": true,
                "unattended_upgrades": "active",
                "ssh_password_auth": false,
                "firewall_active": true,
                "tls_cert_expires_in_days": 60,
                "agent_version": "0.1.0",
                "runtime_version": "0.1.0"
            }
        })),
    )
    .await;
}

#[then("it prints Server Hygiene & Patch Status needing attention")]
async fn prints_hygiene_attention(world: &mut Weft) {
    let outcome = weft(world, "weft servers list", TOKEN).await;
    assert!(
        outcome.stdout.contains("hygiene attention")
            && outcome.stdout.contains("2 security updates")
            && outcome.stdout.contains("reboot required"),
        "expected Server Hygiene & Patch Status on the list:\n{}",
        outcome.stdout
    );
}

#[given(expr = "the server reports a disk {int}% full, and every other check well")]
async fn reports_its_disk(world: &mut Weft, percent: u8) {
    let hygiene = json!({
        "security_updates_pending": 0,
        "reboot_required": false,
        "unattended_upgrades": "active",
        "ssh_password_auth": false,
        "firewall_active": true,
        "disk": { "space_used_percent": percent, "files_used_percent": 7, "keeps_free_percent": 10 }
    });
    let said = json!({ "server": "srv_1", "hygiene": hygiene });
    agent_call(world, "POST", "/v1/agent/hygiene".to_owned(), Some(said)).await;
}

#[given(expr = "the server reports SSH guessing blocked for {int} addresses, and SSH passwords on")]
async fn reports_guessing_blocked(world: &mut Weft, addresses: u64) {
    reports_its_ssh_guard(world, json!({ "on": true, "blocked": addresses })).await;
}

#[given("the server reports SSH guessing not blocked, and SSH passwords on")]
async fn reports_guessing_not_blocked(world: &mut Weft) {
    reports_its_ssh_guard(world, json!({ "on": false, "blocked": 0 })).await;
}

async fn reports_its_ssh_guard(world: &mut Weft, guard: serde_json::Value) {
    let hygiene = json!({
        "security_updates_pending": 0,
        "reboot_required": false,
        "unattended_upgrades": "active",
        "ssh_password_auth": true,
        "firewall_active": true,
        "ssh_guard": guard
    });
    let said = json!({ "server": "srv_1", "hygiene": hygiene });
    agent_call(world, "POST", "/v1/agent/hygiene".to_owned(), Some(said)).await;
}
