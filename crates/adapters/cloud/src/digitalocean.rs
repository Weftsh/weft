//! DigitalOcean's droplets (`https://api.digitalocean.com/v2`): Ubuntu 24.04, tagged, cloud-init from
//! `user_data`.

use serde::Deserialize;
use serde_json::json;
use weft_domain::{MachineId, MonthlyPrice};
use weft_ports::{ComputeProvider, Machine, NewMachine, ProviderError};

use crate::pages::{Lists, NextPage};
use crate::{Api, blocking, digitalocean_ips, machine_id, named, price, read};

/// The image every droplet starts from.
const IMAGE: &str = "ubuntu-24-04-x64";

/// Where its API is, unless a client is made [`at`](DigitalOcean::at) another address.
pub const API: &str = "https://api.digitalocean.com";

#[derive(Debug, Clone)]
pub struct DigitalOcean {
    api: Api,
}

impl Default for DigitalOcean {
    fn default() -> Self {
        Self::at(API)
    }
}

#[derive(Deserialize)]
struct Network {
    ip_address: String,
    #[serde(rename = "type")]
    kind: String,
}

#[derive(Deserialize)]
struct Networks {
    #[serde(default)]
    v4: Vec<Network>,
}

#[derive(Deserialize)]
struct Region {
    slug: String,
}

#[derive(Deserialize)]
struct Droplet {
    id: u64,
    name: String,
    region: Region,
    networks: Option<Networks>,
}

impl Droplet {
    fn machine(self, name: &str) -> Result<Machine, ProviderError> {
        let ipv4 = self
            .networks
            .and_then(|n| n.v4.into_iter().find(|ip| ip.kind == "public"))
            .map(|ip| ip.ip_address);
        Ok(Machine {
            id: machine_id(&self.id.to_string(), name)?,
            name: self.name,
            region: self.region.slug,
            ipv4,
        })
    }
}

/// A droplet size: where it is offered, and what it costs a month in US dollars.
#[derive(Deserialize)]
struct Size {
    slug: String,
    price_monthly: serde_json::Value,
    #[serde(default)]
    regions: Vec<String>,
    /// Whether droplets of this size can be made at all just now.
    #[serde(default = "offered")]
    available: bool,
}

const fn offered() -> bool {
    true
}

/// `GET /v2/sizes`: every droplet size, with its regions and price.
fn sizes(api: &Api, token: &str) -> Result<Vec<Size>, ProviderError> {
    api.list(token, "/v2/sizes", "sizes")
}

pub(crate) fn message(body: &serde_json::Value) -> Option<String> {
    body.get("message").and_then(serde_json::Value::as_str).map(str::to_owned)
}

/// `links.pages.next`: the next page's whole address, there while there is one. Only its number is taken from it: the
/// token goes to the address Weft was given alone.
fn next(body: &serde_json::Value) -> Result<Option<NextPage>, ProviderError> {
    let Some(next) = body.pointer("/links/pages/next").filter(|next| !next.is_null()) else {
        return Ok(None);
    };
    let query = next.as_str().and_then(|url| url.split_once('?')).map_or("", |(_, query)| query);
    let page = query.split('&').find_map(|part| part.strip_prefix("page="));
    match page {
        Some(page) => Ok(Some(("page", page.to_owned()))),
        None => {
            Err(ProviderError::Unavailable(format!("DigitalOcean gave a next page Weft cannot read: {next}")))
        }
    }
}

impl DigitalOcean {
    /// DigitalOcean's API at another address: a stand-in in tests.
    pub fn at(base: &str) -> Self {
        Self { api: Api::at(base, "DigitalOcean", Lists { per_page: 200, next, message }) }
    }
}

impl ComputeProvider for DigitalOcean {
    async fn create(&self, token: &str, machine: &NewMachine<'_>) -> Result<Machine, ProviderError> {
        let mut tags = Vec::with_capacity(1 + machine.extra_tags.len());
        tags.push(machine.tag);
        tags.extend_from_slice(machine.extra_tags);
        let body = json!({
            "name": machine.name, "region": machine.region, "size": machine.size, "image": IMAGE,
            "user_data": machine.user_data, "tags": tags,
        });
        let (api, token) = (self.api.clone(), token.to_owned());
        blocking(move || {
            let answer = api.call("POST", &token, "/v2/droplets", Some(&body))?;
            let body = api.ok(answer, "droplet", message)?;
            read::<Droplet>(body.get("droplet").cloned().unwrap_or_default(), api.name)?.machine(api.name)
        })
        .await
    }

    async fn list(&self, token: &str, tag: &str) -> Result<Vec<Machine>, ProviderError> {
        let (api, token, path) = (self.api.clone(), token.to_owned(), format!("/v2/droplets?tag_name={tag}"));
        blocking(move || {
            let droplets: Vec<Droplet> = api.list(&token, &path, "droplets")?;
            droplets.into_iter().map(|made| made.machine(api.name)).collect()
        })
        .await
    }

    async fn destroy(&self, token: &str, id: &MachineId) -> Result<(), ProviderError> {
        let (api, token, path, id) =
            (self.api.clone(), token.to_owned(), format!("/v2/droplets/{id}"), id.to_string());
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
                sizes(&api, &token)?.into_iter().find(|s| s.slug == size && s.regions.contains(&region));
            let offered = offered.ok_or_else(|| ProviderError::NotFound(format!("{size} in {region}")))?;
            price(&offered.price_monthly, "USD", api.name)
        })
        .await
    }

    async fn regions(&self, token: &str, size: &str) -> Result<Vec<String>, ProviderError> {
        let (api, token, size) = (self.api.clone(), token.to_owned(), size.to_owned());
        blocking(move || {
            let offered = sizes(&api, &token)?.into_iter().filter(|s| s.slug == size && s.available);
            Ok(named(offered.flat_map(|s| s.regions)))
        })
        .await
    }

    async fn sizes(&self, token: &str, region: &str) -> Result<Vec<weft_ports::OfferedSize>, ProviderError> {
        let (api, token, region) = (self.api.clone(), token.to_owned(), region.to_owned());
        blocking(move || crate::sizes::digitalocean(&api, &token, &region)).await
    }

    address_calls!(digitalocean_ips);
}
