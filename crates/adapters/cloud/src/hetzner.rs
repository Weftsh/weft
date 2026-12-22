//! Hetzner Cloud's servers (`https://api.hetzner.cloud/v1`): Ubuntu 24.04, labelled, cloud-init from
//! `user_data`.

use serde::Deserialize;
use serde_json::json;
use weft_domain::{MachineId, MonthlyPrice};
use weft_ports::{ComputeProvider, Machine, NewMachine, ProviderError};

use crate::pages::{Lists, NextPage};
use crate::{Api, blocking, hetzner_ips, machine_id, named, price, read};

/// The image every server starts from.
const IMAGE: &str = "ubuntu-24.04";

/// Where its API is, unless a client is made [`at`](Hetzner::at) another address.
pub const API: &str = "https://api.hetzner.cloud";

#[derive(Debug, Clone)]
pub struct Hetzner {
    api: Api,
}

impl Default for Hetzner {
    fn default() -> Self {
        Self::at(API)
    }
}

#[derive(Deserialize)]
struct Ip {
    ip: String,
}

#[derive(Deserialize)]
struct PublicNet {
    ipv4: Option<Ip>,
}

#[derive(Deserialize)]
struct Location {
    name: String,
}

#[derive(Deserialize)]
struct Datacenter {
    location: Location,
}

#[derive(Deserialize)]
struct Server {
    id: u64,
    name: String,
    public_net: Option<PublicNet>,
    datacenter: Datacenter,
}

impl Server {
    fn machine(self, name: &str) -> Result<Machine, ProviderError> {
        let ipv4 = self.public_net.and_then(|net| net.ipv4).map(|ip| ip.ip);
        Ok(Machine {
            id: machine_id(&self.id.to_string(), name)?,
            name: self.name,
            region: self.datacenter.location.name,
            ipv4,
        })
    }
}

pub(crate) fn message(body: &serde_json::Value) -> Option<String> {
    body.pointer("/error/message").and_then(serde_json::Value::as_str).map(str::to_owned)
}

/// `meta.pagination.next_page`: a page's number, or null after the last.
fn next(body: &serde_json::Value) -> Result<Option<NextPage>, ProviderError> {
    let next = body.pointer("/meta/pagination/next_page").filter(|page| !page.is_null());
    Ok(next.map(|page| ("page", page.to_string())))
}

/// A server type's price in one location: per month, before tax (`net`) and with it (`gross`).
#[derive(Deserialize)]
struct LocationPrice {
    location: String,
    price_monthly: Gross,
}

#[derive(Deserialize)]
struct Gross {
    gross: serde_json::Value,
}

#[derive(Deserialize)]
struct TypePrices {
    name: String,
    prices: Vec<LocationPrice>,
}

/// `GET /v1/pricing`: every server type's prices, in the account's currency.
#[derive(Deserialize)]
struct Pricing {
    currency: String,
    server_types: Vec<TypePrices>,
}

/// `GET /v1/pricing`.
fn pricing(api: &Api, token: &str) -> Result<Pricing, ProviderError> {
    let body = api.ok(api.call("GET", token, "/v1/pricing", None)?, "pricing", message)?;
    read(body.get("pricing").cloned().unwrap_or_default(), api.name)
}

impl Hetzner {
    /// Hetzner's API at another address: a stand-in in tests.
    pub fn at(base: &str) -> Self {
        Self { api: Api::at(base, "Hetzner", Lists { per_page: 50, next, message }) }
    }
}

impl ComputeProvider for Hetzner {
    async fn create(&self, token: &str, machine: &NewMachine<'_>) -> Result<Machine, ProviderError> {
        let body = json!({
            "name": machine.name, "location": machine.region, "server_type": machine.size, "image": IMAGE,
            "user_data": machine.user_data, "labels": { machine.tag: "" },
        });
        let (api, token) = (self.api.clone(), token.to_owned());
        blocking(move || {
            let body = api.ok(api.call("POST", &token, "/v1/servers", Some(&body))?, "server", message)?;
            read::<Server>(body.get("server").cloned().unwrap_or_default(), api.name)?.machine(api.name)
        })
        .await
    }

    async fn list(&self, token: &str, tag: &str) -> Result<Vec<Machine>, ProviderError> {
        let (api, token, path) =
            (self.api.clone(), token.to_owned(), format!("/v1/servers?label_selector={tag}"));
        blocking(move || {
            let servers: Vec<Server> = api.list(&token, &path, "servers")?;
            servers.into_iter().map(|made| made.machine(api.name)).collect()
        })
        .await
    }

    async fn destroy(&self, token: &str, id: &MachineId) -> Result<(), ProviderError> {
        let (api, token, path, id) =
            (self.api.clone(), token.to_owned(), format!("/v1/servers/{id}"), id.to_string());
        blocking(move || api.ok(api.call("DELETE", &token, &path, None)?, &id, message).map(|_| ())).await
    }

    /// The gross monthly price: what an account that pays tax is billed.
    async fn monthly_price(
        &self,
        token: &str,
        region: &str,
        size: &str,
    ) -> Result<MonthlyPrice, ProviderError> {
        let (api, token, region, size) =
            (self.api.clone(), token.to_owned(), region.to_owned(), size.to_owned());
        blocking(move || {
            let pricing = pricing(&api, &token)?;
            let here = pricing
                .server_types
                .into_iter()
                .find(|t| t.name == size)
                .and_then(|t| t.prices.into_iter().find(|p| p.location == region))
                .ok_or_else(|| ProviderError::NotFound(format!("{size} in {region}")))?;
            price(&here.price_monthly.gross, &pricing.currency, api.name)
        })
        .await
    }

    /// The locations Hetzner prices the server type in: where it makes one.
    async fn regions(&self, token: &str, size: &str) -> Result<Vec<String>, ProviderError> {
        let (api, token, size) = (self.api.clone(), token.to_owned(), size.to_owned());
        blocking(move || {
            let types = pricing(&api, &token)?.server_types.into_iter().filter(|t| t.name == size);
            Ok(named(types.flat_map(|t| t.prices).map(|p| p.location)))
        })
        .await
    }

    async fn sizes(&self, token: &str, region: &str) -> Result<Vec<weft_ports::OfferedSize>, ProviderError> {
        let (api, token, region) = (self.api.clone(), token.to_owned(), region.to_owned());
        blocking(move || crate::sizes::hetzner(&api, &token, &region)).await
    }

    address_calls!(hetzner_ips);
}
