//! Each provider's movable addresses, as a stand-in answers for them by its documentation's paths and shapes, beside
//! the servers the other stand-ins keep. A stand-in's own action answers an unknown server with a refusal, not a
//! 404, so the contract's `NotFound` proves the adapter looks the server up first; Vultr's refuses to attach an
//! address that is attached elsewhere, as Vultr does, so moving one proves the adapter detaches it first.

use std::sync::{Arc, Mutex};

use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde_json::{Value, json};

use super::{Servers, Stored, allowed, droplet, instance, pages, server};

/// Addresses on one page, however many are asked for: a list of three takes two.
const A_PAGE: usize = 2;

#[derive(Clone, Debug)]
struct Ip {
    id: u64,
    address: String,
    /// What it was named, as the provider keeps it.
    label: String,
    on: Option<u64>,
}

type Ips = Arc<Mutex<Vec<Ip>>>;
type World = (Servers, Ips);
type Answer = (StatusCode, Json<Value>);

fn make(ips: &Ips, label: &Value) -> Ip {
    let mut all = ips.lock().unwrap();
    let id = 4700 + all.len() as u64;
    let label = label.as_str().unwrap_or_default().to_owned();
    let ip = Ip { id, address: format!("203.0.113.{}", id - 4600), label, on: None };
    all.push(ip.clone());
    ip
}

/// Every address, each as `shown` writes it under `key`, then those the account holds that Weft does not make.
fn all(ips: &Ips, shown: fn(&Ip) -> Value, key: &str, others: &[Value]) -> Value {
    let ips = ips.lock().unwrap();
    let mut listed: Vec<Value> = ips.iter().map(|ip| shown(ip)[key].clone()).collect();
    listed.extend_from_slice(others);
    json!(listed)
}

fn found(ips: &Ips, id: &str) -> Option<Ip> {
    ips.lock().unwrap().iter().find(|ip| ip.id.to_string() == id || ip.address == id).cloned()
}

fn set_on(ips: &Ips, id: u64, on: Option<u64>) {
    ips.lock().unwrap().iter_mut().filter(|ip| ip.id == id).for_each(|ip| ip.on = on);
}

fn drop_ip(ips: &Ips, id: u64) {
    ips.lock().unwrap().retain(|ip| ip.id != id);
}

fn stored(servers: &Servers, id: &str) -> Option<Stored> {
    servers.lock().unwrap().iter().find(|s| s.id.to_string() == id).cloned()
}

fn answer(status: StatusCode, body: Value) -> Answer {
    (status, Json(body))
}

// Hetzner: https://docs.hetzner.cloud/#floating-ips

fn hetzner_error(status: StatusCode, code: &str) -> Answer {
    answer(status, json!({"error": {"code": code, "message": code}}))
}

fn floating(ip: &Ip) -> Value {
    json!({"floating_ip": {"id": ip.id, "ip": ip.address, "server": ip.on, "type": "ipv4", "description": ip.label,
           "home_location": {"name": "fra1"}, "labels": {"weft": ""}}})
}

pub(super) fn hetzner(servers: Servers) -> Router {
    async fn create(State((_, ips)): State<World>, h: HeaderMap, Json(body): Json<Value>) -> Answer {
        if !allowed(&h) {
            return hetzner_error(StatusCode::UNAUTHORIZED, "unauthorized");
        }
        assert_eq!((body["type"].as_str(), body["labels"]["weft"].as_str()), (Some("ipv4"), Some("")));
        if body["home_location"] != "fra1" {
            return hetzner_error(StatusCode::UNPROCESSABLE_ENTITY, "invalid_input");
        }
        answer(StatusCode::CREATED, floating(&make(&ips, &body["description"])))
    }
    async fn list(State((_, ips)): State<World>, h: HeaderMap, Query(asked): Query<pages::Asked>) -> Answer {
        if !allowed(&h) {
            return hetzner_error(StatusCode::UNAUTHORIZED, "unauthorized");
        }
        let v6 =
            json!({"id": 9, "ip": "2001:db8:100::/64", "server": null, "type": "ipv6", "description": null});
        let all = all(&ips, floating, "floating_ip", &[v6]);
        answer(StatusCode::OK, pages::hetzner("floating_ips", &all, A_PAGE, &asked))
    }
    async fn one(State((_, ips)): State<World>, h: HeaderMap, Path(id): Path<String>) -> Answer {
        match (allowed(&h), found(&ips, &id)) {
            (false, _) => hetzner_error(StatusCode::UNAUTHORIZED, "unauthorized"),
            (true, Some(ip)) => answer(StatusCode::OK, floating(&ip)),
            (true, None) => hetzner_error(StatusCode::NOT_FOUND, "not_found"),
        }
    }
    async fn assign(
        State((s, ips)): State<World>,
        h: HeaderMap,
        Path(id): Path<String>,
        Json(b): Json<Value>,
    ) -> Answer {
        let server = b["server"].as_u64().unwrap_or_default();
        match (allowed(&h), found(&ips, &id), stored(&s, &server.to_string())) {
            (false, ..) => hetzner_error(StatusCode::UNAUTHORIZED, "unauthorized"),
            (true, None, _) => hetzner_error(StatusCode::NOT_FOUND, "not_found"),
            (true, Some(_), None) => hetzner_error(StatusCode::UNPROCESSABLE_ENTITY, "invalid_input"),
            (true, Some(ip), Some(_)) => {
                set_on(&ips, ip.id, Some(server));
                answer(
                    StatusCode::CREATED,
                    json!({"action": {"command": "assign_floating_ip", "status": "running"}}),
                )
            }
        }
    }
    async fn remove(State((_, ips)): State<World>, h: HeaderMap, Path(id): Path<String>) -> Answer {
        match (allowed(&h), found(&ips, &id)) {
            (false, _) => hetzner_error(StatusCode::UNAUTHORIZED, "unauthorized"),
            (true, Some(ip)) => {
                drop_ip(&ips, ip.id);
                answer(StatusCode::NO_CONTENT, Value::Null)
            }
            (true, None) => hetzner_error(StatusCode::NOT_FOUND, "not_found"),
        }
    }
    async fn a_server(State((s, _)): State<World>, h: HeaderMap, Path(id): Path<String>) -> Answer {
        match (allowed(&h), stored(&s, &id)) {
            (false, _) => hetzner_error(StatusCode::UNAUTHORIZED, "unauthorized"),
            (true, Some(found)) => answer(StatusCode::OK, json!({"server": server(&found)})),
            (true, None) => hetzner_error(StatusCode::NOT_FOUND, "not_found"),
        }
    }
    Router::new()
        .route("/v1/floating_ips", post(create).get(list))
        .route("/v1/floating_ips/{id}", get(one).delete(remove))
        .route("/v1/floating_ips/{id}/actions/assign", post(assign))
        .route("/v1/servers/{id}", get(a_server))
        .with_state((servers, Ips::default()))
}

// DigitalOcean: https://docs.digitalocean.com/reference/api/digitalocean/#tag/Reserved-IPs

fn do_error(status: StatusCode, id: &str) -> Answer {
    answer(status, json!({"id": id, "message": id}))
}

fn reserved(ip: &Ip) -> Value {
    let droplet = ip.on.map(|id| json!({"id": id, "name": "weft-srv"}));
    json!({"reserved_ip": {"ip": ip.address, "region": {"slug": "fra1"}, "droplet": droplet, "locked": false}})
}

pub(super) fn digitalocean(servers: Servers) -> Router {
    async fn create(State((_, ips)): State<World>, h: HeaderMap, Json(body): Json<Value>) -> Answer {
        if !allowed(&h) {
            return do_error(StatusCode::UNAUTHORIZED, "unauthorized");
        }
        if body["region"] != "fra1" {
            return do_error(StatusCode::UNPROCESSABLE_ENTITY, "unprocessable_entity");
        }
        answer(StatusCode::ACCEPTED, reserved(&make(&ips, &Value::Null)))
    }
    async fn list(State((_, ips)): State<World>, h: HeaderMap, Query(asked): Query<pages::Asked>) -> Answer {
        if !allowed(&h) {
            return do_error(StatusCode::UNAUTHORIZED, "unauthorized");
        }
        let all = all(&ips, reserved, "reserved_ip", &[]);
        answer(StatusCode::OK, pages::digitalocean("reserved_ips", &all, A_PAGE, &asked))
    }
    async fn one(State((_, ips)): State<World>, h: HeaderMap, Path(ip): Path<String>) -> Answer {
        match (allowed(&h), found(&ips, &ip)) {
            (false, _) => do_error(StatusCode::UNAUTHORIZED, "unauthorized"),
            (true, Some(ip)) => answer(StatusCode::OK, reserved(&ip)),
            (true, None) => do_error(StatusCode::NOT_FOUND, "not_found"),
        }
    }
    async fn act(
        State((s, ips)): State<World>,
        h: HeaderMap,
        Path(ip): Path<String>,
        Json(b): Json<Value>,
    ) -> Answer {
        let droplet = b["droplet_id"].as_u64().unwrap_or_default();
        assert_eq!(b["type"], "assign");
        match (allowed(&h), found(&ips, &ip), stored(&s, &droplet.to_string())) {
            (false, ..) => do_error(StatusCode::UNAUTHORIZED, "unauthorized"),
            (true, None, _) => do_error(StatusCode::NOT_FOUND, "not_found"),
            (true, Some(_), None) => do_error(StatusCode::UNPROCESSABLE_ENTITY, "unprocessable_entity"),
            (true, Some(ip), Some(_)) => {
                set_on(&ips, ip.id, Some(droplet));
                answer(StatusCode::CREATED, json!({"action": {"type": "assign_ip", "status": "in-progress"}}))
            }
        }
    }
    async fn remove(State((_, ips)): State<World>, h: HeaderMap, Path(ip): Path<String>) -> Answer {
        match (allowed(&h), found(&ips, &ip)) {
            (false, _) => do_error(StatusCode::UNAUTHORIZED, "unauthorized"),
            (true, Some(ip)) => {
                drop_ip(&ips, ip.id);
                answer(StatusCode::NO_CONTENT, Value::Null)
            }
            (true, None) => do_error(StatusCode::NOT_FOUND, "not_found"),
        }
    }
    async fn a_droplet(State((s, _)): State<World>, h: HeaderMap, Path(id): Path<String>) -> Answer {
        match (allowed(&h), stored(&s, &id)) {
            (false, _) => do_error(StatusCode::UNAUTHORIZED, "unauthorized"),
            (true, Some(found)) => answer(StatusCode::OK, json!({"droplet": droplet(&found)})),
            (true, None) => do_error(StatusCode::NOT_FOUND, "not_found"),
        }
    }
    Router::new()
        .route("/v2/reserved_ips", post(create).get(list))
        .route("/v2/reserved_ips/{ip}", get(one).delete(remove))
        .route("/v2/reserved_ips/{ip}/actions", post(act))
        .route("/v2/droplets/{id}", get(a_droplet))
        .with_state((servers, Ips::default()))
}

// Vultr: https://www.vultr.com/api/#tag/reserved-ip

fn vultr_error(status: StatusCode, said: &str) -> Answer {
    answer(status, json!({"error": said, "status": status.as_u16()}))
}

fn vultr_ip(ip: &Ip) -> Value {
    let on = ip.on.map(|id| id.to_string()).unwrap_or_default();
    json!({"reserved_ip": {"id": format!("cb676a46-66fd-4dfb-b839-44{}", ip.id), "region": "fra1", "ip_type": "v4",
           "subnet": ip.address, "subnet_size": 32, "label": ip.label, "instance_id": on}})
}

/// Vultr's ids end in the stand-in's number.
fn vultr_found(ips: &Ips, id: &str) -> Option<Ip> {
    id.strip_prefix("cb676a46-66fd-4dfb-b839-44").and_then(|n| found(ips, n))
}

pub(super) fn vultr(servers: Servers) -> Router {
    async fn create(State((_, ips)): State<World>, h: HeaderMap, Json(body): Json<Value>) -> Answer {
        if !allowed(&h) {
            return vultr_error(StatusCode::UNAUTHORIZED, "Invalid API token.");
        }
        assert_eq!(body["ip_type"].as_str(), Some("v4"));
        if body["region"] != "fra1" {
            return vultr_error(StatusCode::BAD_REQUEST, "Invalid region.");
        }
        answer(StatusCode::CREATED, vultr_ip(&make(&ips, &body["label"])))
    }
    async fn list(State((_, ips)): State<World>, h: HeaderMap, Query(asked): Query<pages::Asked>) -> Answer {
        if !allowed(&h) {
            return vultr_error(StatusCode::UNAUTHORIZED, "Invalid API token.");
        }
        let v6 = json!({"id": "v6", "ip_type": "v6", "subnet": "2001:db8:5:3cc::", "subnet_size": 64, "label": ""});
        let all = all(&ips, vultr_ip, "reserved_ip", &[v6]);
        answer(StatusCode::OK, pages::vultr("reserved_ips", &all, A_PAGE, &asked))
    }
    async fn one(State((_, ips)): State<World>, h: HeaderMap, Path(id): Path<String>) -> Answer {
        match (allowed(&h), vultr_found(&ips, &id)) {
            (false, _) => vultr_error(StatusCode::UNAUTHORIZED, "Invalid API token."),
            (true, Some(ip)) => answer(StatusCode::OK, vultr_ip(&ip)),
            (true, None) => vultr_error(StatusCode::NOT_FOUND, "Reserved IP not found."),
        }
    }
    async fn attach(
        State((s, ips)): State<World>,
        h: HeaderMap,
        Path(id): Path<String>,
        Json(b): Json<Value>,
    ) -> Answer {
        let instance = b["instance_id"].as_str().unwrap_or_default().to_owned();
        match (allowed(&h), vultr_found(&ips, &id), stored(&s, &instance)) {
            (false, ..) => vultr_error(StatusCode::UNAUTHORIZED, "Invalid API token."),
            (true, None, _) => vultr_error(StatusCode::NOT_FOUND, "Reserved IP not found."),
            (true, Some(ip), _) if ip.on.is_some() => {
                vultr_error(StatusCode::BAD_REQUEST, "Already attached.")
            }
            (true, Some(_), None) => vultr_error(StatusCode::BAD_REQUEST, "Invalid instance."),
            (true, Some(ip), Some(found)) => {
                set_on(&ips, ip.id, Some(found.id));
                answer(StatusCode::NO_CONTENT, Value::Null)
            }
        }
    }
    async fn detach(State((_, ips)): State<World>, h: HeaderMap, Path(id): Path<String>) -> Answer {
        match (allowed(&h), vultr_found(&ips, &id)) {
            (false, _) => vultr_error(StatusCode::UNAUTHORIZED, "Invalid API token."),
            (true, Some(ip)) => {
                set_on(&ips, ip.id, None);
                answer(StatusCode::NO_CONTENT, Value::Null)
            }
            (true, None) => vultr_error(StatusCode::NOT_FOUND, "Reserved IP not found."),
        }
    }
    async fn remove(State((_, ips)): State<World>, h: HeaderMap, Path(id): Path<String>) -> Answer {
        match (allowed(&h), vultr_found(&ips, &id)) {
            (false, _) => vultr_error(StatusCode::UNAUTHORIZED, "Invalid API token."),
            (true, Some(ip)) => {
                drop_ip(&ips, ip.id);
                answer(StatusCode::NO_CONTENT, Value::Null)
            }
            (true, None) => vultr_error(StatusCode::NOT_FOUND, "Reserved IP not found."),
        }
    }
    async fn an_instance(State((s, _)): State<World>, h: HeaderMap, Path(id): Path<String>) -> Answer {
        match (allowed(&h), stored(&s, &id)) {
            (false, _) => vultr_error(StatusCode::UNAUTHORIZED, "Invalid API token."),
            (true, Some(found)) => answer(StatusCode::OK, json!({"instance": instance(&found)})),
            (true, None) => vultr_error(StatusCode::NOT_FOUND, "Invalid instance-id."),
        }
    }
    Router::new()
        .route("/v2/reserved-ips", post(create).get(list))
        .route("/v2/reserved-ips/{id}", get(one).delete(remove))
        .route("/v2/reserved-ips/{id}/attach", post(attach))
        .route("/v2/reserved-ips/{id}/detach", post(detach))
        .route("/v2/instances/{id}", get(an_instance))
        .with_state((servers, Ips::default()))
}
