//! The sizes each provider offers in a region, for a team to pick from: DigitalOcean's `GET /v2/sizes`, Hetzner's
//! `GET /v1/server_types` (what each is) with `GET /v1/pricing` (what each costs, in the account's currency), and
//! Vultr's `GET /v2/plans`. Only sizes that can be made in the region just now, and that run the x86 Ubuntu image
//! every server Weft makes starts from, smallest first.

use std::collections::BTreeMap;

use serde::Deserialize;
use weft_domain::MonthlyPrice;
use weft_ports::{OfferedSize, ProviderError};

use crate::{Api, digitalocean, hetzner, price, read, vultr};

/// Smallest first: by memory, then vCPUs, then name.
fn smallest_first(sizes: &mut Vec<OfferedSize>) {
    sizes.sort_by(|a, b| (a.memory_mb, a.vcpus, &a.slug).cmp(&(b.memory_mb, b.vcpus, &b.slug)));
    sizes.dedup_by(|a, b| a.slug == b.slug);
}

/// A price the provider wrote, or `None` when it wrote none Weft can read: the size is listed all the same.
fn maybe_price(amount: &serde_json::Value, currency: &str, name: &str) -> Option<MonthlyPrice> {
    price(amount, currency, name).ok()
}

/// Hetzner's memory is in gigabytes, a whole number or not.
#[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "memory is small and positive")]
fn gigabytes_in_mb(gb: f64) -> u32 {
    (gb * 1024.0).round().max(0.0) as u32
}

#[derive(Deserialize)]
struct DoSize {
    slug: String,
    #[serde(default)]
    vcpus: u32,
    #[serde(default)]
    memory: u32,
    #[serde(default)]
    disk: u32,
    price_monthly: serde_json::Value,
    #[serde(default)]
    regions: Vec<String>,
    #[serde(default = "yes")]
    available: bool,
}

const fn yes() -> bool {
    true
}

pub(crate) fn digitalocean(api: &Api, token: &str, region: &str) -> Result<Vec<OfferedSize>, ProviderError> {
    let body =
        api.ok(api.call("GET", token, "/v2/sizes?per_page=200", None)?, "sizes", digitalocean::message)?;
    let sizes: Vec<DoSize> = read(body.get("sizes").cloned().unwrap_or_default(), api.name)?;
    let mut offered: Vec<OfferedSize> = sizes
        .into_iter()
        .filter(|s| s.available && s.regions.iter().any(|r| r == region))
        .map(|s| OfferedSize {
            price: maybe_price(&s.price_monthly, "USD", api.name),
            slug: s.slug,
            vcpus: s.vcpus,
            memory_mb: s.memory,
            disk_gb: s.disk,
        })
        .collect();
    smallest_first(&mut offered);
    Ok(offered)
}

#[derive(Deserialize)]
struct ServerType {
    name: String,
    #[serde(default)]
    cores: u32,
    #[serde(default)]
    memory: f64,
    #[serde(default)]
    disk: u32,
    #[serde(default)]
    architecture: Option<String>,
    #[serde(default)]
    deprecated: bool,
    #[serde(default)]
    deprecation: Option<serde_json::Value>,
    /// Where it can be made: each location, and whether it is offered and not out of stock there.
    #[serde(default)]
    locations: Vec<TypeLocation>,
    /// Older answers list the locations by name alone.
    #[serde(default)]
    prices: Vec<TypeLocation>,
}

#[derive(Deserialize)]
struct TypeLocation {
    #[serde(alias = "name")]
    location: String,
    #[serde(default = "yes")]
    available: bool,
}

impl ServerType {
    fn offered_in(&self, region: &str) -> bool {
        let places = if self.locations.is_empty() { &self.prices } else { &self.locations };
        places.iter().any(|l| l.location == region && l.available)
    }

    fn runs_x86_ubuntu(&self) -> bool {
        !self.deprecated
            && self.deprecation.as_ref().is_none_or(serde_json::Value::is_null)
            && self.architecture.as_deref().is_none_or(|a| a == "x86")
    }
}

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
    #[serde(default)]
    prices: Vec<LocationPrice>,
}

#[derive(Deserialize)]
struct Pricing {
    currency: String,
    #[serde(default)]
    server_types: Vec<TypePrices>,
}

pub(crate) fn hetzner(api: &Api, token: &str, region: &str) -> Result<Vec<OfferedSize>, ProviderError> {
    let body = api.ok(
        api.call("GET", token, "/v1/server_types?per_page=50", None)?,
        "server types",
        hetzner::message,
    )?;
    let types: Vec<ServerType> = read(body.get("server_types").cloned().unwrap_or_default(), api.name)?;
    let body = api.ok(api.call("GET", token, "/v1/pricing", None)?, "pricing", hetzner::message)?;
    let pricing: Pricing = read(body.get("pricing").cloned().unwrap_or_default(), api.name)?;
    let prices: BTreeMap<&str, &serde_json::Value> = pricing
        .server_types
        .iter()
        .filter_map(|t| {
            let here = t.prices.iter().find(|p| p.location == region)?;
            Some((t.name.as_str(), &here.price_monthly.gross))
        })
        .collect();
    let mut offered: Vec<OfferedSize> = types
        .iter()
        .filter(|t| t.runs_x86_ubuntu() && t.offered_in(region))
        .map(|t| OfferedSize {
            slug: t.name.clone(),
            vcpus: t.cores,
            memory_mb: gigabytes_in_mb(t.memory),
            disk_gb: t.disk,
            price: prices.get(t.name.as_str()).and_then(|p| maybe_price(p, &pricing.currency, api.name)),
        })
        .collect();
    smallest_first(&mut offered);
    Ok(offered)
}

#[derive(Deserialize)]
struct Plan {
    id: String,
    #[serde(default)]
    vcpu_count: u32,
    #[serde(default)]
    ram: u32,
    #[serde(default)]
    disk: u32,
    monthly_cost: serde_json::Value,
    #[serde(default)]
    locations: Vec<String>,
    /// `vc2`, `vhf`, `voc`, ...; bare metal (`vbm`) is not a server Weft installs on this way.
    #[serde(default, rename = "type")]
    kind: String,
    #[serde(default)]
    arch: Option<String>,
}

pub(crate) fn vultr(api: &Api, token: &str, region: &str) -> Result<Vec<OfferedSize>, ProviderError> {
    let body = api.ok(api.call("GET", token, "/v2/plans?per_page=500", None)?, "plans", vultr::message)?;
    let plans: Vec<Plan> = read(body.get("plans").cloned().unwrap_or_default(), api.name)?;
    let mut offered: Vec<OfferedSize> = plans
        .into_iter()
        .filter(|p| p.locations.iter().any(|l| l == region))
        .filter(|p| p.kind != "vbm" && p.arch.as_deref().is_none_or(|a| a == "x64"))
        .map(|p| OfferedSize {
            price: maybe_price(&p.monthly_cost, "USD", api.name),
            slug: p.id,
            vcpus: p.vcpu_count,
            memory_mb: p.ram,
            disk_gb: p.disk,
        })
        .collect();
    smallest_first(&mut offered);
    Ok(offered)
}
