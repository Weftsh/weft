//! Each provider against a stand-in for its API, answering as its documentation says: no test reaches a
//! cloud. The stand-ins share a store of servers; each speaks its provider's paths and shapes.

use std::sync::{Arc, Mutex};

use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::routing::{delete, get};
use axum::{Json, Router};
use serde_json::{Value, json};
use weft_ports::{ComputeProvider, NewMachine, ProviderError};
use weft_testkit::compute_provider::Account;

use super::*;

#[path = "tests_pages.rs"]
mod pages;

#[path = "tests_prices.rs"]
mod prices;

#[path = "tests_addresses.rs"]
mod addresses;

#[path = "tests_sizes.rs"]
mod sizes_tests;

#[path = "tests_redirect.rs"]
mod redirect;

#[path = "tests_closing.rs"]
mod closing;

#[path = "tests_trust.rs"]
mod trust;

#[path = "tests_servers.rs"]
mod servers;
use servers::{digitalocean, droplet, hetzner, instance, server, vultr};

#[derive(Clone, Debug)]
struct Stored {
    id: u64,
    name: String,
    region: String,
    /// Every tag the create request carried; list matches when any equals the query.
    tags: Vec<String>,
    user_data: String,
}

type Servers = Arc<Mutex<Vec<Stored>>>;

fn allowed(headers: &HeaderMap) -> bool {
    headers.get("authorization").and_then(|v| v.to_str().ok()) == Some("Bearer provider-token")
}

fn field(body: &Value, name: &str) -> String {
    body.get(name).and_then(Value::as_str).unwrap_or_default().to_owned()
}

fn tags_of(body: &Value) -> Vec<String> {
    body.get("tags")
        .and_then(Value::as_array)
        .map(|tags| tags.iter().filter_map(Value::as_str).map(str::to_owned).collect())
        .unwrap_or_default()
}

/// Keeps a new server if the region and size are the account's; its id, or why not.
fn keep(
    servers: &Servers,
    name: String,
    region: String,
    size: &str,
    tags: Vec<String>,
    user_data: String,
) -> Result<Stored, ()> {
    if region != "fra1" || size != "small" {
        return Err(());
    }
    let mut all = servers.lock().unwrap();
    let stored = Stored { id: 100 + all.len() as u64, name, region, tags, user_data };
    all.push(stored.clone());
    Ok(stored)
}

fn remove(servers: &Servers, id: &str) -> bool {
    let mut all = servers.lock().unwrap();
    let before = all.len();
    all.retain(|s| s.id.to_string() != id);
    all.len() < before
}

fn tagged(servers: &Servers, tag: &str) -> Vec<Stored> {
    servers.lock().unwrap().iter().filter(|s| s.tags.iter().any(|t| t == tag)).cloned().collect()
}

// DigitalOcean: https://docs.digitalocean.com/reference/api/digitalocean/#tag/Droplets

async fn serve(app: Router) -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await });
    base
}

fn run<F: std::future::Future>(future: F) -> F::Output {
    tokio::runtime::Builder::new_multi_thread().enable_all().build().unwrap().block_on(future)
}

/// The contract's account in a stand-in made by `make`.
async fn stand_in<P: ComputeProvider>(make: impl Future<Output = (P, Servers)>) -> (Account<P>, Servers) {
    let (provider, servers) = make.await;
    (Account::stand_in(provider), servers)
}

mod on_digitalocean {
    use super::*;

    async fn make() -> (DigitalOcean, Servers) {
        let servers = Servers::default();
        (
            DigitalOcean::at(
                &serve(
                    digitalocean(Arc::clone(&servers))
                        .merge(prices::digitalocean())
                        .merge(addresses::digitalocean(Arc::clone(&servers))),
                )
                .await,
                &Trust::default(),
            ),
            servers,
        )
    }

    weft_testkit::compute_provider_contract!(async stand_in(make()), run);

    /// What a real account's guard does when a case ends half-way (decision 0125), proved where it costs nothing.
    #[test]
    fn a_cases_guard_removes_what_it_left_and_every_server_under_its_tag_alone() {
        run(async {
            let (account, servers) = stand_in(make()).await;
            let left = account.create(1, "").await;
            let address = account.create_address().await;
            account.provider.route_address(&account.token, &address.id, left.id.as_str()).await.unwrap();
            let untold = NewMachine {
                name: "x",
                region: "fra1",
                size: "small",
                user_data: "",
                tag: &account.tag,
                extra_tags: &[],
            };
            account.provider.create(&account.token, &untold).await.unwrap();
            let weft = NewMachine { name: "weft-srv-1", tag: "weft", ..untold };
            account.provider.create(&account.token, &weft).await.unwrap();

            drop(crate::leftovers::Leftovers::new(
                account.provider.clone(),
                &account.token,
                &account.tag,
                account.made(),
            ));

            let kept: Vec<String> =
                servers.lock().unwrap().iter().map(|server| server.name.clone()).collect();
            assert_eq!(kept, ["weft-srv-1"], "the case's servers, told or not, and no other");
            let gone = account.provider.address(&account.token, &address.id).await;
            assert!(matches!(gone, Err(ProviderError::NotFound(_))), "{gone:?}");
        });
    }

    #[test]
    fn gives_the_droplet_its_cloud_init_and_reads_its_public_address() {
        run(async {
            let (provider, servers) = make().await;
            let new = NewMachine {
                name: "weft-srv-1",
                region: "fra1",
                size: "small",
                user_data: "#!/bin/bash\n",
                tag: "weft",
                extra_tags: &["weft-team-team_default"],
            };
            let made = provider.create("provider-token", &new).await.unwrap();
            assert_eq!(made.ipv4.as_deref(), Some("203.0.113.7"), "the public address, not the private one");
            let (user_data, tags) = {
                let kept = &servers.lock().unwrap()[0];
                (kept.user_data.clone(), kept.tags.clone())
            };
            assert_eq!(user_data, "#!/bin/bash\n");
            assert_eq!(tags, ["weft", "weft-team-team_default"]);
            let by_platform = provider.list("provider-token", "weft").await.unwrap();
            assert_eq!(by_platform.len(), 1, "discovery still finds it by the platform tag alone");
            let by_team = provider.list("provider-token", "weft-team-team_default").await.unwrap();
            assert_eq!(by_team.len(), 1, "and by the team's tag");
        });
    }

    #[test]
    fn prices_a_size_in_dollars_and_names_its_regions_only_where_it_is_offered() {
        run(async {
            let (provider, _) = make().await;
            assert_eq!(
                provider.monthly_price("provider-token", "fra1", "small").await.unwrap().words(),
                "$24.00"
            );
            let elsewhere = provider.monthly_price("provider-token", "fra1", "large").await;
            assert!(matches!(elsewhere, Err(ProviderError::NotFound(_))), "{elsewhere:?}");
            let regions = |size| provider.regions("provider-token", size);
            assert_eq!(regions("small").await.unwrap(), ["fra1", "nyc1"]);
            assert_eq!(regions("large").await.unwrap(), ["nyc1"]);
            assert!(regions("withdrawn").await.unwrap().is_empty(), "a size DigitalOcean no longer makes");
            assert!(regions("none").await.unwrap().is_empty());
        });
    }
}

mod on_hetzner {
    use super::*;

    async fn make() -> (Hetzner, Servers) {
        let servers = Servers::default();
        let stand_in = hetzner(Arc::clone(&servers)).merge(prices::hetzner());
        (
            Hetzner::at(
                &serve(stand_in.merge(addresses::hetzner(Arc::clone(&servers)))).await,
                &Trust::default(),
            ),
            servers,
        )
    }

    weft_testkit::compute_provider_contract!(async stand_in(make()), run);

    #[test]
    fn prices_a_server_type_where_it_is_with_tax_and_names_where_it_is() {
        run(async {
            let (provider, _) = make().await;
            let price = provider.monthly_price("provider-token", "fra1", "small").await.unwrap();
            assert_eq!(price.words(), "€4.51");
            let elsewhere = provider.monthly_price("provider-token", "fra1", "large").await;
            assert!(matches!(elsewhere, Err(ProviderError::NotFound(_))), "{elsewhere:?}");
            let regions = |size| provider.regions("provider-token", size);
            assert_eq!(regions("small").await.unwrap(), ["fra1", "nbg1"]);
            assert_eq!(regions("large").await.unwrap(), ["nbg1"]);
            assert!(regions("none").await.unwrap().is_empty());
        });
    }
}

mod on_vultr {
    use super::*;

    async fn make() -> (Vultr, Servers) {
        let servers = Servers::default();
        let stand_in = vultr(Arc::clone(&servers)).merge(prices::vultr());
        (
            Vultr::at(
                &serve(stand_in.merge(addresses::vultr(Arc::clone(&servers)))).await,
                &Trust::default(),
            ),
            servers,
        )
    }

    weft_testkit::compute_provider_contract!(async stand_in(make()), run);

    #[test]
    fn sends_cloud_init_in_base64_and_has_no_address_until_vultr_assigns_one() {
        run(async {
            let (provider, servers) = make().await;
            let new = NewMachine {
                name: "weft-srv-1",
                region: "fra1",
                size: "small",
                user_data: "#!/bin/bash\n",
                tag: "weft",
                extra_tags: &[],
            };
            let made = provider.create("provider-token", &new).await.unwrap();
            assert_eq!(made.ipv4, None, "0.0.0.0 is no address");
            assert_eq!(servers.lock().unwrap()[0].user_data, "IyEvYmluL2Jhc2gK");
        });
    }

    #[test]
    fn prices_a_plan_in_dollars_and_names_its_regions_only_where_it_is_offered() {
        run(async {
            let (provider, _) = make().await;
            assert_eq!(
                provider.monthly_price("provider-token", "fra1", "small").await.unwrap().words(),
                "$20.00"
            );
            let elsewhere = provider.monthly_price("provider-token", "fra1", "large").await;
            assert!(matches!(elsewhere, Err(ProviderError::NotFound(_))), "{elsewhere:?}");
            let regions = |size| provider.regions("provider-token", size);
            assert_eq!(regions("small").await.unwrap(), ["ewr", "fra1"]);
            assert_eq!(regions("large").await.unwrap(), ["ewr"]);
            assert!(regions("none").await.unwrap().is_empty());
        });
    }
}

/// Weft finds an address whose answer was lost by its name, and takes none of an account's for its own where the provider
/// names none (`CloudKind::names_addresses`).
#[test]
fn every_provider_but_digitalocean_says_what_an_address_was_named() {
    async fn named(provider: impl ComputeProvider) -> (Option<String>, Option<String>) {
        let made = provider.create_address("provider-token", "fra1", "weft-edge-1").await.unwrap();
        (provider.addresses("provider-token").await.unwrap().remove(0).label, made.label)
    }
    run(async {
        let name = Some("weft-edge-1".to_owned());
        let servers = Servers::default;
        let hetzner = Hetzner::at(&serve(addresses::hetzner(servers())).await, &Trust::default());
        assert_eq!(named(hetzner).await, (name.clone(), name.clone()));
        let vultr = Vultr::at(&serve(addresses::vultr(servers())).await, &Trust::default());
        assert_eq!(named(vultr).await, (name.clone(), name));
        let digitalocean =
            DigitalOcean::at(&serve(addresses::digitalocean(servers())).await, &Trust::default());
        assert_eq!(named(digitalocean).await, (None, None));
        let naming = weft_domain::CloudKind::ALL.iter().filter(|kind| kind.names_addresses()).count();
        assert_eq!(naming, 2);
    });
}
