//! Hetzner Cloud's Floating IPs (`/v1/floating_ips`): made in a location, assigned to a server by an action, which
//! moves one from the server it was on.

use serde::Deserialize;
use serde_json::json;
use weft_ports::{FloatingAddress, ProviderError};

use crate::hetzner::message;
use crate::{Api, ip, read};

#[derive(Deserialize)]
struct FloatingIp {
    id: u64,
    ip: String,
    server: Option<u64>,
}

fn address(body: &serde_json::Value, name: &str) -> Result<FloatingAddress, ProviderError> {
    let made: FloatingIp = read(body.get("floating_ip").cloned().unwrap_or_default(), name)?;
    Ok(FloatingAddress {
        id: made.id.to_string(),
        address: ip(&made.ip, name)?,
        routed_to: made.server.map(|id| id.to_string()),
    })
}

/// A server's id as Hetzner numbers them: anything else names no server there.
fn number(id: &str, what: &str) -> Result<u64, ProviderError> {
    id.parse().map_err(|_| ProviderError::NotFound(format!("{what} {id}")))
}

pub(crate) fn create(
    api: &Api,
    token: &str,
    region: &str,
    label: &str,
) -> Result<FloatingAddress, ProviderError> {
    let body = json!({
        "type": "ipv4", "home_location": region, "description": label, "labels": { "weft": "" },
    });
    let made = api.ok(api.call("POST", token, "/v1/floating_ips", Some(&body))?, "floating IP", message)?;
    address(&made, api.name)
}

pub(crate) fn get(api: &Api, token: &str, id: &str) -> Result<FloatingAddress, ProviderError> {
    let path = format!("/v1/floating_ips/{}", number(id, "floating IP")?);
    address(&api.ok(api.call("GET", token, &path, None)?, id, message)?, api.name)
}

/// The server is looked up first, so one that is not there is `NotFound` whatever the action would say.
pub(crate) fn route(api: &Api, token: &str, id: &str, machine: &str) -> Result<(), ProviderError> {
    let server = number(machine, "server")?;
    api.ok(api.call("GET", token, &format!("/v1/servers/{server}"), None)?, machine, message)?;
    let path = format!("/v1/floating_ips/{}/actions/assign", number(id, "floating IP")?);
    api.ok(api.call("POST", token, &path, Some(&json!({ "server": server })))?, id, message).map(|_| ())
}

/// Hetzner unassigns a Floating IP it deletes.
pub(crate) fn delete(api: &Api, token: &str, id: &str) -> Result<(), ProviderError> {
    let path = format!("/v1/floating_ips/{}", number(id, "floating IP")?);
    api.ok(api.call("DELETE", token, &path, None)?, id, message).map(|_| ())
}
