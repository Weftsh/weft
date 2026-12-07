//! Each provider against a stand-in for its API, answering as its documentation says: no test reaches a
//! cloud. The stand-ins share a store of servers; each speaks its provider's paths and shapes.

use std::sync::{Arc, Mutex};

use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::routing::{delete, get};
use axum::{Json, Router};
use serde_json::{Value, json};
use weft_ports::{ComputeProvider, NewMachine, ProviderError};

use super::*;

#[path = "tests_prices.rs"]
mod prices;

#[path = "tests_addresses.rs"]
mod addresses;

#[path = "tests_redirect.rs"]
mod redirect;

#[derive(Clone, Debug)]
struct Stored {
    id: u64,
    name: String,
    region: String,
    tag: String,
    user_data: String,
}

type Servers = Arc<Mutex<Vec<Stored>>>;

fn allowed(headers: &HeaderMap) -> bool {
    headers.get("authorization").and_then(|v| v.to_str().ok()) == Some("Bearer provider-token")
}

fn field(body: &Value, name: &str) -> String {
    body.get(name).and_then(Value::as_str).unwrap_or_default().to_owned()
}

/// Keeps a new server if the region and size are the account's; its id, or why not.
fn keep(
    servers: &Servers,
    name: String,
    region: String,
    size: &str,
    tag: String,
    user_data: String,
) -> Result<Stored, ()> {
    if region != "fra1" || size != "small" {
        return Err(());
    }
    let mut all = servers.lock().unwrap();
    let stored = Stored { id: 100 + all.len() as u64, name, region, tag, user_data };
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
    servers.lock().unwrap().iter().filter(|s| s.tag == tag).cloned().collect()
}

// DigitalOcean: https://docs.digitalocean.com/reference/api/digitalocean/#tag/Droplets

fn droplet(s: &Stored) -> Value {
    json!({"id": s.id, "name": s.name, "region": {"slug": s.region},
           "networks": {"v4": [{"ip_address": "10.0.0.2", "type": "private"}, {"ip_address": "203.0.113.7", "type": "public"}]}})
}

fn digitalocean(servers: Servers) -> Router {
    async fn create(
        State(s): State<Servers>,
        headers: HeaderMap,
        Json(body): Json<Value>,
    ) -> (StatusCode, Json<Value>) {
        if !allowed(&headers) {
            return (
                StatusCode::UNAUTHORIZED,
                Json(json!({"id": "unauthorized", "message": "Unable to authenticate you"})),
            );
        }
        assert_eq!(field(&body, "image"), "ubuntu-24-04-x64");
        let tag = body["tags"][0].as_str().unwrap_or_default().to_owned();
        match keep(
            &s,
            field(&body, "name"),
            field(&body, "region"),
            &field(&body, "size"),
            tag,
            field(&body, "user_data"),
        ) {
            Ok(stored) => (StatusCode::ACCEPTED, Json(json!({"droplet": droplet(&stored)}))),
            Err(()) => (
                StatusCode::UNPROCESSABLE_ENTITY,
                Json(json!({"id": "unprocessable_entity", "message": "Region is not available"})),
            ),
        }
    }
    async fn list(
        State(s): State<Servers>,
        headers: HeaderMap,
        Query(q): Query<std::collections::HashMap<String, String>>,
    ) -> (StatusCode, Json<Value>) {
        if !allowed(&headers) {
            return (
                StatusCode::UNAUTHORIZED,
                Json(json!({"id": "unauthorized", "message": "Unable to authenticate you"})),
            );
        }
        let droplets: Vec<Value> =
            tagged(&s, q.get("tag_name").map_or("", String::as_str)).iter().map(droplet).collect();
        (StatusCode::OK, Json(json!({"droplets": droplets})))
    }
    async fn destroy(State(s): State<Servers>, headers: HeaderMap, Path(id): Path<String>) -> StatusCode {
        match (allowed(&headers), remove(&s, &id)) {
            (false, _) => StatusCode::UNAUTHORIZED,
            (true, true) => StatusCode::NO_CONTENT,
            (true, false) => StatusCode::NOT_FOUND,
        }
    }
    Router::new()
        .route("/v2/droplets", get(list).post(create))
        .route("/v2/droplets/{id}", delete(destroy))
        .with_state(servers)
}

// Hetzner: https://docs.hetzner.cloud/#servers

fn server(s: &Stored) -> Value {
    json!({"id": s.id, "name": s.name, "public_net": {"ipv4": {"ip": "203.0.113.8"}},
           "datacenter": {"name": format!("{}-dc14", s.region), "location": {"name": s.region}}})
}

fn hetzner(servers: Servers) -> Router {
    fn refused() -> (StatusCode, Json<Value>) {
        (
            StatusCode::UNAUTHORIZED,
            Json(json!({"error": {"code": "unauthorized", "message": "unable to authenticate"}})),
        )
    }
    async fn create(
        State(s): State<Servers>,
        headers: HeaderMap,
        Json(body): Json<Value>,
    ) -> (StatusCode, Json<Value>) {
        if !allowed(&headers) {
            return refused();
        }
        assert_eq!(field(&body, "image"), "ubuntu-24.04");
        let tag = body["labels"].as_object().and_then(|l| l.keys().next().cloned()).unwrap_or_default();
        match keep(
            &s,
            field(&body, "name"),
            field(&body, "location"),
            &field(&body, "server_type"),
            tag,
            field(&body, "user_data"),
        ) {
            Ok(stored) => (
                StatusCode::CREATED,
                Json(json!({"server": server(&stored), "action": {"id": 1}, "root_password": null})),
            ),
            Err(()) => (
                StatusCode::UNPROCESSABLE_ENTITY,
                Json(json!({"error": {"code": "invalid_input", "message": "location not found"}})),
            ),
        }
    }
    async fn list(
        State(s): State<Servers>,
        headers: HeaderMap,
        Query(q): Query<std::collections::HashMap<String, String>>,
    ) -> (StatusCode, Json<Value>) {
        if !allowed(&headers) {
            return refused();
        }
        let servers: Vec<Value> =
            tagged(&s, q.get("label_selector").map_or("", String::as_str)).iter().map(server).collect();
        (StatusCode::OK, Json(json!({"servers": servers, "meta": {"pagination": {"page": 1}}})))
    }
    async fn destroy(
        State(s): State<Servers>,
        headers: HeaderMap,
        Path(id): Path<String>,
    ) -> (StatusCode, Json<Value>) {
        match (allowed(&headers), remove(&s, &id)) {
            (false, _) => refused(),
            (true, true) => (StatusCode::OK, Json(json!({"action": {"id": 2, "command": "delete_server"}}))),
            (true, false) => (
                StatusCode::NOT_FOUND,
                Json(json!({"error": {"code": "not_found", "message": "server not found"}})),
            ),
        }
    }
    Router::new()
        .route("/v1/servers", get(list).post(create))
        .route("/v1/servers/{id}", delete(destroy))
        .with_state(servers)
}

// Vultr: https://www.vultr.com/api/#tag/instances

fn instance(s: &Stored) -> Value {
    json!({"id": format!("{}", s.id), "label": s.name, "region": s.region, "main_ip": "0.0.0.0", "status": "pending"})
}

fn vultr(servers: Servers) -> Router {
    fn refused() -> (StatusCode, Json<Value>) {
        (StatusCode::UNAUTHORIZED, Json(json!({"error": "Invalid API token.", "status": 401})))
    }
    async fn create(
        State(s): State<Servers>,
        headers: HeaderMap,
        Json(body): Json<Value>,
    ) -> (StatusCode, Json<Value>) {
        if !allowed(&headers) {
            return refused();
        }
        assert_eq!(body["os_id"], 2284);
        let tag = body["tags"][0].as_str().unwrap_or_default().to_owned();
        match keep(
            &s,
            field(&body, "label"),
            field(&body, "region"),
            &field(&body, "plan"),
            tag,
            field(&body, "user_data"),
        ) {
            Ok(stored) => (StatusCode::ACCEPTED, Json(json!({"instance": instance(&stored)}))),
            Err(()) => (StatusCode::BAD_REQUEST, Json(json!({"error": "Invalid region.", "status": 400}))),
        }
    }
    async fn list(
        State(s): State<Servers>,
        headers: HeaderMap,
        Query(q): Query<std::collections::HashMap<String, String>>,
    ) -> (StatusCode, Json<Value>) {
        if !allowed(&headers) {
            return refused();
        }
        let instances: Vec<Value> =
            tagged(&s, q.get("tag").map_or("", String::as_str)).iter().map(instance).collect();
        (StatusCode::OK, Json(json!({"instances": instances, "meta": {"total": instances.len()}})))
    }
    async fn destroy(
        State(s): State<Servers>,
        headers: HeaderMap,
        Path(id): Path<String>,
    ) -> (StatusCode, Json<Value>) {
        match (allowed(&headers), remove(&s, &id)) {
            (false, _) => refused(),
            (true, true) => (StatusCode::NO_CONTENT, Json(Value::Null)),
            (true, false) => {
                (StatusCode::NOT_FOUND, Json(json!({"error": "Invalid instance-id.", "status": 404})))
            }
        }
    }
    Router::new()
        .route("/v2/instances", get(list).post(create))
        .route("/v2/instances/{id}", delete(destroy))
        .with_state(servers)
}

async fn serve(app: Router) -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await });
    base
}

fn run<F: std::future::Future>(future: F) -> F::Output {
    tokio::runtime::Builder::new_multi_thread().enable_all().build().unwrap().block_on(future)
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
            ),
            servers,
        )
    }

    weft_testkit::compute_provider_contract!(async make(), run);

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
            };
            let made = provider.create("provider-token", &new).await.unwrap();
            assert_eq!(made.ipv4.as_deref(), Some("203.0.113.7"), "the public address, not the private one");
            assert_eq!(servers.lock().unwrap()[0].user_data, "#!/bin/bash\n");
        });
    }

    #[test]
    fn prices_a_size_in_dollars_only_where_it_is_offered() {
        run(async {
            let (provider, _) = make().await;
            assert_eq!(
                provider.monthly_price("provider-token", "fra1", "small").await.unwrap().words(),
                "$24.00"
            );
            let elsewhere = provider.monthly_price("provider-token", "fra1", "large").await;
            assert!(matches!(elsewhere, Err(ProviderError::NotFound(_))), "{elsewhere:?}");
        });
    }
}

mod on_hetzner {
    use super::*;

    async fn make() -> (Hetzner, Servers) {
        let servers = Servers::default();
        let stand_in = hetzner(Arc::clone(&servers)).merge(prices::hetzner());
        (Hetzner::at(&serve(stand_in.merge(addresses::hetzner(Arc::clone(&servers)))).await), servers)
    }

    weft_testkit::compute_provider_contract!(async make(), run);

    #[test]
    fn prices_a_server_type_where_it_is_with_tax_in_the_accounts_currency() {
        run(async {
            let (provider, _) = make().await;
            let price = provider.monthly_price("provider-token", "fra1", "small").await.unwrap();
            assert_eq!(price.words(), "€4.51");
            let elsewhere = provider.monthly_price("provider-token", "fra1", "large").await;
            assert!(matches!(elsewhere, Err(ProviderError::NotFound(_))), "{elsewhere:?}");
        });
    }
}

mod on_vultr {
    use super::*;

    async fn make() -> (Vultr, Servers) {
        let servers = Servers::default();
        let stand_in = vultr(Arc::clone(&servers)).merge(prices::vultr());
        (Vultr::at(&serve(stand_in.merge(addresses::vultr(Arc::clone(&servers)))).await), servers)
    }

    weft_testkit::compute_provider_contract!(async make(), run);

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
            };
            let made = provider.create("provider-token", &new).await.unwrap();
            assert_eq!(made.ipv4, None, "0.0.0.0 is no address");
            assert_eq!(servers.lock().unwrap()[0].user_data, "IyEvYmluL2Jhc2gK");
        });
    }

    #[test]
    fn prices_a_plan_in_dollars_only_where_it_is_offered() {
        run(async {
            let (provider, _) = make().await;
            assert_eq!(
                provider.monthly_price("provider-token", "fra1", "small").await.unwrap().words(),
                "$20.00"
            );
            let elsewhere = provider.monthly_price("provider-token", "fra1", "large").await;
            assert!(matches!(elsewhere, Err(ProviderError::NotFound(_))), "{elsewhere:?}");
        });
    }
}
