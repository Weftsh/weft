//! DigitalOcean's Reserved IPs (`/v2/reserved_ips`): made in a region, known by the address itself, and assigned to
//! a droplet by an action, which moves one from the droplet it was on. DigitalOcean names none, so a label is not
//! kept.

use serde::Deserialize;
use serde_json::json;
use weft_ports::{FloatingAddress, ProviderError};

use crate::digitalocean::message;
use crate::{Api, ip, read};

#[derive(Deserialize)]
struct Droplet {
    id: u64,
}

#[derive(Deserialize)]
struct ReservedIp {
    ip: String,
    droplet: Option<Droplet>,
}

impl ReservedIp {
    fn address(self, name: &str) -> Result<FloatingAddress, ProviderError> {
        Ok(FloatingAddress {
            address: ip(&self.ip, name)?,
            id: self.ip,
            routed_to: self.droplet.map(|d| d.id.to_string()),
            label: None,
        })
    }
}

fn address(body: &serde_json::Value, name: &str) -> Result<FloatingAddress, ProviderError> {
    read::<ReservedIp>(body.get("reserved_ip").cloned().unwrap_or_default(), name)?.address(name)
}

/// The address an id names: anything else names no reserved IP, and is never put in a path.
fn named(id: &str) -> Result<core::net::IpAddr, ProviderError> {
    id.parse().map_err(|_| ProviderError::NotFound(format!("reserved IP {id}")))
}

pub(crate) fn create(
    api: &Api,
    token: &str,
    region: &str,
    _label: &str,
) -> Result<FloatingAddress, ProviderError> {
    let body = json!({ "region": region });
    let made = api.ok(api.call("POST", token, "/v2/reserved_ips", Some(&body))?, "reserved IP", message)?;
    address(&made, api.name)
}

/// IPv4 all of them: its IPv6 ones are listed at another path.
pub(crate) fn list(api: &Api, token: &str) -> Result<Vec<FloatingAddress>, ProviderError> {
    let all: Vec<ReservedIp> = api.list(token, "/v2/reserved_ips", "reserved_ips")?;
    all.into_iter().map(|ip| ip.address(api.name)).collect()
}

pub(crate) fn get(api: &Api, token: &str, id: &str) -> Result<FloatingAddress, ProviderError> {
    let answer = api.call("GET", token, &format!("/v2/reserved_ips/{}", named(id)?), None)?;
    address(&api.ok(answer, id, message)?, api.name)
}

/// The droplet is looked up first, so one that is not there is `NotFound` whatever the action would say.
pub(crate) fn route(api: &Api, token: &str, id: &str, machine: &str) -> Result<(), ProviderError> {
    let droplet: u64 = machine.parse().map_err(|_| ProviderError::NotFound(format!("droplet {machine}")))?;
    api.ok(api.call("GET", token, &format!("/v2/droplets/{droplet}"), None)?, machine, message)?;
    let path = format!("/v2/reserved_ips/{}/actions", named(id)?);
    let body = json!({ "type": "assign", "droplet_id": droplet });
    api.ok(api.call("POST", token, &path, Some(&body))?, id, message).map(|_| ())
}

pub(crate) fn delete(api: &Api, token: &str, id: &str) -> Result<(), ProviderError> {
    let path = format!("/v2/reserved_ips/{}", named(id)?);
    api.ok(api.call("DELETE", token, &path, None)?, id, message).map(|_| ())
}
