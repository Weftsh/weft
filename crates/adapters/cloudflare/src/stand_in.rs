//! A stand-in for Cloudflare's API that answers as its documentation says (envelopes, error codes, pages, the
//! `comment.startswith`, `name.exact` and `type` filters, TXT content as quoted strings): no test reaches Cloudflare.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use axum::extract::{Path, Query, Request, State};
use axum::http::{HeaderMap, StatusCode};
use axum::middleware::{Next, from_fn_with_state};
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get};
use axum::{Json, Router};
use serde_json::{Value, json};
use weft_reach::Trust;

use crate::Cloudflare;

pub(crate) const TOKEN: &str = "cf-token";

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Stored {
    pub(crate) id: String,
    pub(crate) zone: String,
    pub(crate) kind: String,
    pub(crate) name: String,
    pub(crate) content: String,
    pub(crate) ttl: u64,
    pub(crate) proxied: bool,
    pub(crate) comment: String,
}

#[derive(Debug, Default)]
pub(crate) struct Account {
    /// (id, name) of each zone the token can see.
    pub(crate) zones: Vec<(String, String)>,
    pub(crate) records: Vec<Stored>,
    made: u64,
    /// The most records a page holds, whatever is asked for.
    pub(crate) page_size: usize,
    /// Lists leave out what another control plane made a moment ago, which a new record then duplicates.
    pub(crate) lists_lag: bool,
    /// Another control plane removes each record just before a delete reaches it.
    pub(crate) removed_elsewhere: bool,
    /// How many more records can be made or removed before the API is down; no end with none.
    pub(crate) writes_left: Option<usize>,
    /// How many pages of records it was asked for.
    pub(crate) pages_asked: u64,
    /// The `Retry-After` it refuses every call with, having taken all the calls it takes for now.
    pub(crate) limited: Option<&'static str>,
    /// Every list says there is another page, whatever it holds.
    pub(crate) always_another_page: bool,
}

pub(crate) type Shared = Arc<Mutex<Account>>;
type Answer = (StatusCode, Json<Value>);

fn ok(result: Value, info: Option<Value>) -> Answer {
    let mut body = json!({"success": true, "errors": [], "messages": []});
    body["result"] = result;
    if let Some(info) = info {
        body["result_info"] = info;
    }
    (StatusCode::OK, Json(body))
}

fn failed(status: StatusCode, code: i64, message: &str) -> Answer {
    let body = json!({"success": false, "errors": [{"code": code, "message": message}], "messages": [], "result": null});
    (status, Json(body))
}

fn allowed(headers: &HeaderMap) -> Result<(), Answer> {
    let token = headers.get("authorization").and_then(|v| v.to_str().ok());
    match token == Some(&format!("Bearer {TOKEN}")) {
        true => Ok(()),
        false => Err(failed(StatusCode::FORBIDDEN, 10000, "Authentication error")),
    }
}

fn known(account: &Account, zone: &str) -> Result<String, Answer> {
    let found = account.zones.iter().find(|(id, _)| id == zone).map(|(_, name)| name.clone());
    found.ok_or_else(|| {
        failed(
            StatusCode::NOT_FOUND,
            7003,
            &format!("Could not route to /zones/{zone}, perhaps your object identifier is invalid?"),
        )
    })
}

/// One of the writes the API has left before it is down.
fn up(account: &mut Account) -> Result<(), Answer> {
    match &mut account.writes_left {
        Some(0) => Err(failed(StatusCode::SERVICE_UNAVAILABLE, 10013, "Server Error")),
        Some(left) => {
            *left -= 1;
            Ok(())
        }
        None => Ok(()),
    }
}

fn shown(r: &Stored) -> Value {
    json!({"id": r.id, "type": r.kind, "name": r.name, "content": r.content, "ttl": r.ttl, "proxied": r.proxied,
           "comment": r.comment})
}

async fn zones(
    State(account): State<Shared>,
    headers: HeaderMap,
    Query(q): Query<HashMap<String, String>>,
) -> Answer {
    if let Err(refused) = allowed(&headers) {
        return refused;
    }
    let account = account.lock().unwrap();
    let wanted = |name: &String| q.get("name").is_none_or(|n| n == name);
    let found: Vec<Value> = account
        .zones
        .iter()
        .filter(|(_, name)| wanted(name))
        .map(|(id, name)| json!({"id": id, "name": name}))
        .collect();
    ok(json!(found), None)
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
    let matches = |r: &&Stored| {
        r.zone == zone
            && q.get("comment.startswith").is_none_or(|c| r.comment.starts_with(c.as_str()))
            && q.get("name.exact").is_none_or(|n| *n == r.name)
            && q.get("type").is_none_or(|k| *k == r.kind)
            && !(account.lists_lag && r.id.starts_with("elsewhere"))
    };
    let all: Vec<Value> = account.records.iter().filter(matches).map(shown).collect();
    let per_page =
        q.get("per_page").and_then(|p| p.parse().ok()).unwrap_or(100).min(account.page_size).max(1);
    let page: usize = q.get("page").and_then(|p| p.parse().ok()).unwrap_or(1);
    let pages = all.len().div_ceil(per_page).max(1);
    let pages = if account.always_another_page { page + 1 } else { pages };
    let shown: Vec<Value> = all.iter().skip((page - 1) * per_page).take(per_page).cloned().collect();
    let info = json!({"page": page, "per_page": per_page, "count": shown.len(), "total_count": all.len(),
                      "total_pages": pages});
    ok(json!(shown), Some(info))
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
    let zone_name = match known(&account, &zone) {
        Ok(name) => name,
        Err(unknown) => return unknown,
    };
    if let Err(down) = up(&mut account) {
        return down;
    }
    let field = |key: &str| body[key].as_str().unwrap_or_default().to_owned();
    let (kind, name, content) = (field("type"), field("name"), field("content"));
    let content_fits = match kind.as_str() {
        "A" => content.parse::<std::net::Ipv4Addr>().is_ok(),
        "AAAA" => content.parse::<std::net::Ipv6Addr>().is_ok(),
        // One quoted character-string, as Cloudflare's documentation writes TXT content.
        "TXT" => {
            content.len() > 2 && content.starts_with('"') && content.ends_with('"') && content.len() <= 257
        }
        _ => false,
    };
    let ttl = body["ttl"].as_u64().unwrap_or(1);
    if !content_fits
        || !(ttl == 1 || (60..=86400).contains(&ttl))
        || !name.ends_with(&format!(".{zone_name}"))
    {
        return failed(StatusCode::BAD_REQUEST, 9000, "DNS record is invalid");
    }
    let same = |r: &Stored| r.zone == zone && r.name == name && r.kind == kind && r.content == content;
    if account.records.iter().any(same) {
        return failed(StatusCode::BAD_REQUEST, 81058, "An identical record already exists.");
    }
    account.made += 1;
    let stored = Stored {
        id: format!("rec{}", account.made),
        zone,
        kind,
        name,
        content,
        ttl,
        proxied: body["proxied"].as_bool().unwrap_or(false),
        comment: field("comment"),
    };
    account.records.push(stored.clone());
    ok(shown(&stored), None)
}

async fn remove(
    State(account): State<Shared>,
    headers: HeaderMap,
    Path((zone, id)): Path<(String, String)>,
) -> Answer {
    if let Err(refused) = allowed(&headers) {
        return refused;
    }
    let mut account = account.lock().unwrap();
    if let Err(refused) = known(&account, &zone).and_then(|_| up(&mut account)) {
        return refused;
    }
    let before = account.records.len();
    account.records.retain(|r| !(r.zone == zone && r.id == id));
    match account.records.len() < before && !account.removed_elsewhere {
        true => ok(json!({"id": id}), None),
        false => failed(StatusCode::NOT_FOUND, 81044, "Record does not exist."),
    }
}

/// Its answer to every call once it has taken as many as it takes for now.
async fn rate(State(account): State<Shared>, request: Request, next: Next) -> Response {
    let limited = account.lock().unwrap().limited;
    match limited {
        Some(wait) => {
            let (status, said) = failed(
                StatusCode::TOO_MANY_REQUESTS,
                971,
                "Please wait and consider throttling your request speed",
            );
            (status, [("retry-after", wait)], said).into_response()
        }
        None => next.run(request).await,
    }
}

pub(crate) async fn serve(account: Shared) -> String {
    let app = Router::new()
        .route("/client/v4/zones", get(zones))
        .route("/client/v4/zones/{zone}/dns_records", get(list).post(create))
        .route("/client/v4/zones/{zone}/dns_records/{id}", delete(remove))
        .layer(from_fn_with_state(Arc::clone(&account), rate))
        .with_state(account);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}/client/v4", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await });
    base
}

pub(crate) fn run<F: std::future::Future>(future: F) -> F::Output {
    tokio::runtime::Builder::new_multi_thread().enable_all().build().unwrap().block_on(future)
}

pub(crate) fn account(zones: &[(&str, &str)]) -> Shared {
    let zones = zones.iter().map(|(id, name)| ((*id).to_owned(), (*name).to_owned())).collect();
    Arc::new(Mutex::new(Account { zones, page_size: 5000, ..Account::default() }))
}

pub(crate) async fn make() -> (Cloudflare, Shared) {
    let account = account(&[("z-weft", "weft.test"), ("z-other", "other.test")]);
    (Cloudflare::at(&serve(Arc::clone(&account)).await, TOKEN, &["weft.test"], &Trust::default()), account)
}

/// A record of the zone's owner's, or one left as another control plane made it.
pub(crate) fn someone_elses(id: &str, kind: &str, name: &str, content: &str, comment: &str) -> Stored {
    let zone = "z-weft".to_owned();
    let (kind, name, content, comment) =
        (kind.to_owned(), name.to_owned(), content.to_owned(), comment.to_owned());
    Stored { id: id.to_owned(), zone, kind, name, content, ttl: 300, proxied: true, comment }
}
