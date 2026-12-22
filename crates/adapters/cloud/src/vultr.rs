//! Vultr's instances (`https://api.vultr.com/v2`): Ubuntu 24.04, tagged, cloud-init from `user_data`, which
//! Vultr takes in base64.

use serde::Deserialize;
use serde_json::json;
use weft_domain::{MachineId, MonthlyPrice};
use weft_ports::{ComputeProvider, Machine, NewMachine, ProviderError};

use crate::pages::{Lists, NextPage};
use crate::{Api, blocking, machine_id, named, price, read, vultr_ips};

/// Ubuntu 24.04 LTS x64, as Vultr numbers its images.
const OS_ID: u32 = 2284;

/// Where its API is, unless a client is made [`at`](Vultr::at) another address.
pub const API: &str = "https://api.vultr.com";

#[derive(Debug, Clone)]
pub struct Vultr {
    api: Api,
}

impl Default for Vultr {
    fn default() -> Self {
        Self::at(API)
    }
}

#[derive(Deserialize)]
struct Instance {
    id: String,
    label: String,
    region: String,
    main_ip: Option<String>,
}

impl Instance {
    fn machine(self, name: &str) -> Result<Machine, ProviderError> {
        // Vultr says 0.0.0.0 until the address is assigned.
        let ipv4 = self.main_ip.filter(|ip| ip != "0.0.0.0" && !ip.is_empty());
        Ok(Machine { id: machine_id(&self.id, name)?, name: self.label, region: self.region, ipv4 })
    }
}

pub(crate) fn message(body: &serde_json::Value) -> Option<String> {
    body.get("error").and_then(serde_json::Value::as_str).map(str::to_owned)
}

/// `meta.links.next`: a cursor for the next page, empty after the last.
fn next(body: &serde_json::Value) -> Result<Option<NextPage>, ProviderError> {
    let next = body.pointer("/meta/links/next").and_then(serde_json::Value::as_str).unwrap_or_default();
    Ok((!next.is_empty()).then(|| ("cursor", next.to_owned())))
}

/// Standard base64 with padding, as Vultr reads `user_data`.
pub(crate) fn base64(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b = [
            chunk.first().copied().unwrap_or(0),
            chunk.get(1).copied().unwrap_or(0),
            chunk.get(2).copied().unwrap_or(0),
        ];
        let n = (u32::from(b[0]) << 16) | (u32::from(b[1]) << 8) | u32::from(b[2]);
        for (i, shift) in [18, 12, 6, 0].into_iter().enumerate() {
            let index = usize::try_from((n >> shift) & 63).unwrap_or(0);
            out.push(if i <= chunk.len() {
                char::from(ALPHABET.get(index).copied().unwrap_or(b'A'))
            } else {
                '='
            });
        }
    }
    out
}

/// A plan: where it is offered, and what it costs a month in US dollars.
#[derive(Deserialize)]
struct Plan {
    id: String,
    monthly_cost: serde_json::Value,
    #[serde(default)]
    locations: Vec<String>,
}

/// `GET /v2/plans`: every plan, with its locations and price.
fn plans(api: &Api, token: &str) -> Result<Vec<Plan>, ProviderError> {
    api.list(token, "/v2/plans", "plans")
}

impl Vultr {
    /// Vultr's API at another address: a stand-in in tests.
    pub fn at(base: &str) -> Self {
        Self { api: Api::at(base, "Vultr", Lists { per_page: 500, next, message }) }
    }
}

impl ComputeProvider for Vultr {
    async fn create(&self, token: &str, machine: &NewMachine<'_>) -> Result<Machine, ProviderError> {
        let body = json!({
            "label": machine.name, "hostname": machine.name, "region": machine.region, "plan": machine.size,
            "os_id": OS_ID, "user_data": base64(machine.user_data.as_bytes()), "tags": [machine.tag],
        });
        let (api, token) = (self.api.clone(), token.to_owned());
        blocking(move || {
            let body =
                api.ok(api.call("POST", &token, "/v2/instances", Some(&body))?, "instance", message)?;
            read::<Instance>(body.get("instance").cloned().unwrap_or_default(), api.name)?.machine(api.name)
        })
        .await
    }

    async fn list(&self, token: &str, tag: &str) -> Result<Vec<Machine>, ProviderError> {
        let (api, token, path) = (self.api.clone(), token.to_owned(), format!("/v2/instances?tag={tag}"));
        blocking(move || {
            let instances: Vec<Instance> = api.list(&token, &path, "instances")?;
            instances.into_iter().map(|made| made.machine(api.name)).collect()
        })
        .await
    }

    async fn destroy(&self, token: &str, id: &MachineId) -> Result<(), ProviderError> {
        let (api, token, path, id) =
            (self.api.clone(), token.to_owned(), format!("/v2/instances/{id}"), id.to_string());
        blocking(move || api.ok(api.call("DELETE", &token, &path, None)?, &id, message).map(|_| ())).await
    }

    async fn monthly_price(
        &self,
        token: &str,
        region: &str,
        size: &str,
    ) -> Result<MonthlyPrice, ProviderError> {
        let (api, token, region, size) =
            (self.api.clone(), token.to_owned(), region.to_owned(), size.to_owned());
        blocking(move || {
            let offered =
                plans(&api, &token)?.into_iter().find(|p| p.id == size && p.locations.contains(&region));
            let offered = offered.ok_or_else(|| ProviderError::NotFound(format!("{size} in {region}")))?;
            price(&offered.monthly_cost, "USD", api.name)
        })
        .await
    }

    async fn regions(&self, token: &str, size: &str) -> Result<Vec<String>, ProviderError> {
        let (api, token, size) = (self.api.clone(), token.to_owned(), size.to_owned());
        blocking(move || {
            Ok(named(plans(&api, &token)?.into_iter().filter(|p| p.id == size).flat_map(|p| p.locations)))
        })
        .await
    }

    async fn sizes(&self, token: &str, region: &str) -> Result<Vec<weft_ports::OfferedSize>, ProviderError> {
        let (api, token, region) = (self.api.clone(), token.to_owned(), region.to_owned());
        blocking(move || crate::sizes::vultr(&api, &token, &region)).await
    }

    address_calls!(vultr_ips);
}
