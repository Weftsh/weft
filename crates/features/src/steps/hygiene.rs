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
