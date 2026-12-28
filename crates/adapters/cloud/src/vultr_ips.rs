//! Vultr's Reserved IPs (`/v2/reserved-ips`): made in a region with a label, its address in `subnet`, attached to
//! an instance, and detached first from the instance it was on.

use serde::Deserialize;
use serde_json::json;
use weft_ports::{FloatingAddress, ProviderError};

use crate::vultr::message;
use crate::{Api, ip, read};

#[derive(Deserialize)]
struct ReservedIp {
    id: String,
    subnet: String,
    /// Empty while it is attached to none.
    #[serde(default)]
    instance_id: Option<String>,
    #[serde(default)]
    label: String,
    ip_type: String,
}

impl ReservedIp {
    fn address(self, name: &str) -> Result<FloatingAddress, ProviderError> {
        Ok(FloatingAddress {
            id: self.id,
            address: ip(&self.subnet, name)?,
            routed_to: self.instance_id.filter(|id| !id.is_empty()),
            label: Some(self.label),
        })
    }
}

fn address(body: &serde_json::Value, name: &str) -> Result<FloatingAddress, ProviderError> {
    read::<ReservedIp>(body.get("reserved_ip").cloned().unwrap_or_default(), name)?.address(name)
}

/// An id as Vultr writes them (a UUID): anything else names nothing there, and is never put in a path.
fn checked<'a>(id: &'a str, what: &str) -> Result<&'a str, ProviderError> {
    let fits = !id.is_empty() && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-');
    if fits { Ok(id) } else { Err(ProviderError::NotFound(format!("{what} {id}"))) }
}

pub(crate) fn create(
    api: &Api,
    token: &str,
    region: &str,
    label: &str,
) -> Result<FloatingAddress, ProviderError> {
    let body = json!({ "region": region, "ip_type": "v4", "label": label });
    let made = api.ok(api.call("POST", token, "/v2/reserved-ips", Some(&body))?, "reserved IP", message)?;
    address(&made, api.name)
}

/// The IPv4 ones: Weft makes no other.
pub(crate) fn list(api: &Api, token: &str) -> Result<Vec<FloatingAddress>, ProviderError> {
    let all: Vec<ReservedIp> = api.list(token, "/v2/reserved-ips", "reserved_ips")?;
    all.into_iter().filter(|ip| ip.ip_type == "v4").map(|ip| ip.address(api.name)).collect()
}

pub(crate) fn get(api: &Api, token: &str, id: &str) -> Result<FloatingAddress, ProviderError> {
    let answer =
        api.call("GET", token, &format!("/v2/reserved-ips/{}", checked(id, "reserved IP")?), None)?;
    address(&api.ok(answer, id, message)?, api.name)
}

/// The instance is looked up first, so one that is not there is `NotFound`; an address attached elsewhere is
/// detached before it is attached here.
pub(crate) fn route(api: &Api, token: &str, id: &str, machine: &str) -> Result<(), ProviderError> {
    let instance = checked(machine, "instance")?;
    api.ok(api.call("GET", token, &format!("/v2/instances/{instance}"), None)?, machine, message)?;
    let now = get(api, token, id)?;
    let path = format!("/v2/reserved-ips/{}", checked(id, "reserved IP")?);
    match now.routed_to.as_deref() {
        Some(here) if here == instance => return Ok(()),
        Some(_) => {
            api.ok(api.call("POST", token, &format!("{path}/detach"), None)?, id, message)?;
        }
        None => {}
    }
    let body = json!({ "instance_id": instance });
    api.ok(api.call("POST", token, &format!("{path}/attach"), Some(&body))?, id, message).map(|_| ())
}

pub(crate) fn delete(api: &Api, token: &str, id: &str) -> Result<(), ProviderError> {
    let path = format!("/v2/reserved-ips/{}", checked(id, "reserved IP")?);
    api.ok(api.call("DELETE", token, &path, None)?, id, message).map(|_| ())
}
