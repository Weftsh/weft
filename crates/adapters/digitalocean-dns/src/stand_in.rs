//! A stand-in for DigitalOcean's Domains API that answers as its documentation says: JSON envelopes, relative
//! names, FQDN filters, pages, and its error answers. No test reaches DigitalOcean.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use axum::Json;
use axum::Router;
use axum::extract::{Path, Query, Request, State};
use axum::http::{HeaderMap, StatusCode};
use axum::middleware::{Next, from_fn_with_state};
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get};
use serde_json::{Value, json};
use weft_reach::Trust;

use crate::DigitalOcean;

pub(crate) const TOKEN: &str = "do-token";

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Stored {
    pub(crate) id: u64,
    pub(crate) zone: String,
    pub(crate) kind: String,
    pub(crate) name: String,
    pub(crate) data: String,
    pub(crate) ttl: u64,
}

#[derive(Debug, Default)]
pub(crate) struct Account {
    /// Domain names the token can see.
    pub(crate) domains: Vec<String>,
    pub(crate) records: Vec<Stored>,
    pub(crate) made: u64,
    /// The most records a page holds, whatever is asked for.
    pub(crate) page_size: usize,
    /// How many more records can be made or removed before the API is down; no end with none.
    pub(crate) writes_left: Option<usize>,
    /// How many pages of records it was asked for.
    pub(crate) pages_asked: usize,
    /// The `Retry-After` it refuses every call with, having taken all the calls it takes for now.
    pub(crate) limited: Option<&'static str>,
    /// The list that says there is another page, whatever it holds: `domains`, or `domain_records`.
    pub(crate) always_another_page_of: &'static str,
    /// How many pages of any list it was asked for.
    pub(crate) pages_listed: u64,
}

pub(crate) type Shared = Arc<Mutex<Account>>;
type Answer = (StatusCode, Json<Value>);

fn ok(body: Value) -> Answer {
    (StatusCode::OK, Json(body))
}

fn failed(status: StatusCode, message: &str) -> Answer {
    (status, Json(json!({"id": "error", "message": message})))
}

fn allowed(headers: &HeaderMap) -> Result<(), Answer> {
    let token = headers.get("authorization").and_then(|v| v.to_str().ok());
    match token == Some(&format!("Bearer {TOKEN}")) {
        true => Ok(()),
        false => Err(failed(StatusCode::UNAUTHORIZED, "Unable to authenticate you.")),
    }
}

fn known(account: &Account, zone: &str) -> Result<(), Answer> {
    match account.domains.iter().any(|name| name == zone) {
        true => Ok(()),
        false => Err(failed(StatusCode::NOT_FOUND, &format!("Domain `{zone}` not found."))),
    }
}

/// One of the writes the API has left before it is down.
fn up(account: &mut Account) -> Result<(), Answer> {
    match &mut account.writes_left {
        Some(0) => Err(failed(StatusCode::SERVICE_UNAVAILABLE, "Server Error")),
        Some(left) => {
            *left -= 1;
            Ok(())
        }
        None => Ok(()),
    }
}

fn shown(r: &Stored) -> Value {
    json!({"id": r.id, "type": r.kind, "name": relative_of(&r.name, &r.zone), "data": r.data, "ttl": r.ttl,
           "priority": null, "port": null, "weight": null, "flags": null, "tag": null})
}

fn relative_of(name: &str, zone: &str) -> String {
    crate::relative(name, zone)
}

fn page(account: &mut Account, of: &str, all: &[Value], q: &HashMap<String, String>) -> (Vec<Value>, Value) {
    account.pages_listed += 1;
    let per_page = q.get("per_page").and_then(|p| p.parse().ok()).unwrap_or(20).min(account.page_size).max(1);
    let page: usize = q.get("page").and_then(|p| p.parse().ok()).unwrap_or(1);
    let pages = all.len().div_ceil(per_page).max(1);
    let shown: Vec<Value> = all.iter().skip((page - 1) * per_page).take(per_page).cloned().collect();
    let mut links = json!({});
    if page < pages || account.always_another_page_of == of {
        links["pages"] = json!({"next": format!("?page={}", page + 1)});
    }
    let meta = json!({"total": all.len()});
    (shown, json!({"links": links, "meta": meta}))
}

async fn domains(
    State(account): State<Shared>,
    headers: HeaderMap,
    Query(q): Query<HashMap<String, String>>,
) -> Answer {
    if let Err(refused) = allowed(&headers) {
        return refused;
    }
    let mut account = account.lock().unwrap();
    let all: Vec<Value> = account.domains.iter().map(|name| json!({"name": name})).collect();
    let (shown, page_info) = page(&mut account, "domains", &all, &q);
    let mut body = json!({"domains": shown});
    if let (Some(links), Some(meta)) = (page_info.get("links"), page_info.get("meta")) {
        body["links"] = links.clone();
        body["meta"] = meta.clone();
    }
    ok(body)
}

async fn list(
    State(account): State<Shared>,
    headers: HeaderMap,
    Path(zone): Path<String>,
    Query(q): Query<HashMap<String, String>>,
) -> Answer {
    if let Err(refused) = allowed(&headers) {
        return refused;
    }
    let mut account = account.lock().unwrap();
    account.pages_asked += 1;
    if let Err(unknown) = known(&account, &zone) {
        return unknown;
    }
    let wanted_name = q.get("name").map(|n| crate::lowercase(n));
    let wanted_type = q.get("type").cloned();
    let all: Vec<Value> = account
        .records
        .iter()
        .filter(|r| {
            r.zone == zone
                && wanted_name.as_ref().is_none_or(|n| &r.name == n)
                && wanted_type.as_ref().is_none_or(|t| &r.kind == t)
        })
        .map(shown)
        .collect();
    let (shown, page_info) = page(&mut account, "domain_records", &all, &q);
    let mut body = json!({"domain_records": shown});
    if let (Some(links), Some(meta)) = (page_info.get("links"), page_info.get("meta")) {
        body["links"] = links.clone();
        body["meta"] = meta.clone();
    }
    ok(body)
}

async fn create(
    State(account): State<Shared>,
    headers: HeaderMap,
    Path(zone): Path<String>,
    Json(body): Json<Value>,
) -> Answer {
    if let Err(refused) = allowed(&headers) {
        return refused;
    }
    let mut account = account.lock().unwrap();
    if let Err(refused) = known(&account, &zone).and_then(|()| up(&mut account)) {
        return refused;
    }
    let field = |key: &str| body[key].as_str().unwrap_or_default().to_owned();
    let (kind, relative, data) = (field("type"), field("name"), field("data"));
    let content_fits = match kind.as_str() {
        "A" => data.parse::<std::net::Ipv4Addr>().is_ok(),
        "AAAA" => data.parse::<std::net::Ipv6Addr>().is_ok(),
        "TXT" => !data.is_empty() && data.len() <= 255,
        "CNAME" => !data.is_empty(),
        _ => false,
    };
    let ttl = body["ttl"].as_u64().unwrap_or(1800);
    if !content_fits || !(30..=86400).contains(&ttl) {
        return failed(StatusCode::UNPROCESSABLE_ENTITY, "invalid record");
    }
    let name = crate::fqdn(&relative, &zone);
    let same = |r: &Stored| r.zone == zone && r.name == name && r.kind == kind && r.data == data;
    if account.records.iter().any(same) {
        return failed(StatusCode::UNPROCESSABLE_ENTITY, "Record already exists");
    }
    account.made += 1;
    let stored = Stored { id: account.made, zone, kind, name, data, ttl };
    account.records.push(stored.clone());
    ok(json!({"domain_record": shown(&stored)}))
}

async fn remove(
    State(account): State<Shared>,
    headers: HeaderMap,
    Path((zone, id)): Path<(String, u64)>,
) -> Answer {
    if let Err(refused) = allowed(&headers) {
        return refused;
    }
    let mut account = account.lock().unwrap();
    if let Err(refused) = known(&account, &zone).and_then(|()| up(&mut account)) {
        return refused;
    }
    let before = account.records.len();
    account.records.retain(|r| !(r.zone == zone && r.id == id));
    match account.records.len() < before {
        true => (StatusCode::NO_CONTENT, Json(Value::Null)),
        false => failed(StatusCode::NOT_FOUND, "Record not found"),
    }
}

/// Its answer to every call once it has taken as many as it takes for now.
async fn rate(State(account): State<Shared>, request: Request, next: Next) -> Response {
    let limited = account.lock().unwrap().limited;
    match limited {
        Some(wait) => {
            let (status, said) = failed(StatusCode::TOO_MANY_REQUESTS, "API rate limit exceeded.");
            (status, [("retry-after", wait)], said).into_response()
        }
        None => next.run(request).await,
    }
}

pub(crate) async fn serve(account: Shared) -> String {
    let app = Router::new()
        .route("/v2/domains", get(domains))
        .route("/v2/domains/{zone}/records", get(list).post(create))
        .route("/v2/domains/{zone}/records/{id}", delete(remove))
        .layer(from_fn_with_state(Arc::clone(&account), rate))
        .with_state(account);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}/v2", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await });
    base
}

pub(crate) fn run<F: std::future::Future>(future: F) -> F::Output {
    tokio::runtime::Builder::new_multi_thread().enable_all().build().unwrap().block_on(future)
}

pub(crate) fn account(domains: &[&str]) -> Shared {
    let domains = domains.iter().map(|name| (*name).to_owned()).collect();
    Arc::new(Mutex::new(Account { domains, page_size: 200, ..Account::default() }))
}

pub(crate) async fn make() -> (DigitalOcean, Shared) {
    let account = account(&["weft.test", "other.test"]);
    (DigitalOcean::at(&serve(Arc::clone(&account)).await, TOKEN, &["weft.test"], &Trust::default()), account)
}

/// A record of the domain's owner's.
pub(crate) fn someone_elses(id: u64, kind: &str, name: &str, data: &str) -> Stored {
    Stored { id, zone: "weft.test".into(), kind: kind.into(), name: name.into(), data: data.into(), ttl: 300 }
}
