//! The stand-ins' servers: DigitalOcean's droplets, Hetzner's servers and Vultr's instances, made, listed and
//! removed as each provider's API does, with the account's token alone.

use super::*;

pub(super) fn droplet(s: &Stored) -> Value {
    json!({"id": s.id, "name": s.name, "region": {"slug": s.region},
           "networks": {"v4": [{"ip_address": "10.0.0.2", "type": "private"}, {"ip_address": "203.0.113.7", "type": "public"}]}})
}

pub(super) fn digitalocean(servers: Servers) -> Router {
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

pub(super) fn server(s: &Stored) -> Value {
    json!({"id": s.id, "name": s.name, "public_net": {"ipv4": {"ip": "203.0.113.8"}},
           "datacenter": {"name": format!("{}-dc14", s.region), "location": {"name": s.region}}})
}

pub(super) fn hetzner(servers: Servers) -> Router {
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

pub(super) fn instance(s: &Stored) -> Value {
    json!({"id": format!("{}", s.id), "label": s.name, "region": s.region, "main_ip": "0.0.0.0", "status": "pending"})
}

pub(super) fn vultr(servers: Servers) -> Router {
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
