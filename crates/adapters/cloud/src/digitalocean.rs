//! DigitalOcean's droplets (`https://api.digitalocean.com/v2`): Ubuntu 24.04, tagged, cloud-init from
//! `user_data`.

use serde::Deserialize;
use serde_json::json;
use weft_ports::{ComputeProvider, Machine, NewMachine, ProviderError};

use crate::{Api, blocking, read};

/// The image every droplet starts from.
const IMAGE: &str = "ubuntu-24-04-x64";

#[derive(Debug, Clone)]
pub struct DigitalOcean {
    api: Api,
}

impl Default for DigitalOcean {
    fn default() -> Self {
        Self::at("https://api.digitalocean.com")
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

impl From<Droplet> for Machine {
    fn from(droplet: Droplet) -> Self {
        let ipv4 = droplet
            .networks
            .and_then(|n| n.v4.into_iter().find(|ip| ip.kind == "public"))
            .map(|ip| ip.ip_address);
        Self { id: droplet.id.to_string(), name: droplet.name, region: droplet.region.slug, ipv4 }
    }
}

fn message(body: &serde_json::Value) -> Option<String> {
    body.get("message").and_then(serde_json::Value::as_str).map(str::to_owned)
}

impl DigitalOcean {
    /// DigitalOcean's API at another address: a stand-in in tests.
    pub fn at(base: &str) -> Self {
        Self { api: Api::at(base, "DigitalOcean") }
    }
}

impl ComputeProvider for DigitalOcean {
    async fn create(&self, token: &str, machine: &NewMachine<'_>) -> Result<Machine, ProviderError> {
        let body = json!({
            "name": machine.name, "region": machine.region, "size": machine.size, "image": IMAGE,
            "user_data": machine.user_data, "tags": [machine.tag],
        });
        let (api, token) = (self.api.clone(), token.to_owned());
        blocking(move || {
            let answer = api.call("POST", &token, "/v2/droplets", Some(&body))?;
            let body = api.ok(answer, "droplet", message)?;
            Ok(read::<Droplet>(body.get("droplet").cloned().unwrap_or_default(), api.name)?.into())
        })
        .await
    }

    async fn list(&self, token: &str, tag: &str) -> Result<Vec<Machine>, ProviderError> {
        let (api, token, path) =
            (self.api.clone(), token.to_owned(), format!("/v2/droplets?tag_name={tag}&per_page=200"));
        blocking(move || {
            let body = api.ok(api.call("GET", &token, &path, None)?, "droplets", message)?;
            let droplets: Vec<Droplet> = read(body.get("droplets").cloned().unwrap_or_default(), api.name)?;
            Ok(droplets.into_iter().map(Machine::from).collect())
        })
        .await
    }

    async fn destroy(&self, token: &str, id: &str) -> Result<(), ProviderError> {
        let (api, token, path, id) =
            (self.api.clone(), token.to_owned(), format!("/v2/droplets/{id}"), id.to_owned());
        blocking(move || api.ok(api.call("DELETE", &token, &path, None)?, &id, message).map(|_| ())).await
    }
}
