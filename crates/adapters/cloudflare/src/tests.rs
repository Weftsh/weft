//! The adapter against a stand-in for Cloudflare's API that answers as its documentation says (envelopes,
//! error codes, pages, the `comment.exact` and `name.exact` filters): no test reaches Cloudflare.

use std::collections::HashMap;

use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::routing::{delete, get};
use axum::{Json, Router};
use weft_ports::Dns;

use super::*;

const TOKEN: &str = "cf-token";

#[derive(Clone, Debug, PartialEq)]
struct Stored {
    id: String,
    zone: String,
    kind: String,
    name: String,
    content: String,
    ttl: u64,
    proxied: bool,
    comment: String,
}

#[derive(Debug, Default)]
struct Account {
    /// (id, name) of each zone the token can see.
    zones: Vec<(String, String)>,
    records: Vec<Stored>,
    made: u64,
    /// The most records a page holds, whatever is asked for.
    page_size: usize,
    /// Lists leave out what another control plane made a moment ago, which a new record then duplicates.
    lists_lag: bool,
    /// Another control plane removes each record just before a delete reaches it.
    removed_elsewhere: bool,
}

type Shared = Arc<Mutex<Account>>;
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
    let account = account.lock().unwrap();
    if let Err(unknown) = known(&account, &zone) {
        return unknown;
    }
    let matches = |r: &&Stored| {
        r.zone == zone
            && q.get("comment.exact").is_none_or(|c| *c == r.comment)
            && q.get("name.exact").is_none_or(|n| *n == r.name)
            && !(account.lists_lag && r.id.starts_with("elsewhere"))
    };
    let all: Vec<Value> = account.records.iter().filter(matches).map(shown).collect();
    let per_page =
        q.get("per_page").and_then(|p| p.parse().ok()).unwrap_or(100).min(account.page_size).max(1);
    let page: usize = q.get("page").and_then(|p| p.parse().ok()).unwrap_or(1);
    let pages = all.len().div_ceil(per_page).max(1);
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
    let field = |key: &str| body[key].as_str().unwrap_or_default().to_owned();
    let (kind, name, content) = (field("type"), field("name"), field("content"));
    let address_fits = match kind.as_str() {
        "A" => content.parse::<std::net::Ipv4Addr>().is_ok(),
        "AAAA" => content.parse::<std::net::Ipv6Addr>().is_ok(),
        _ => false,
    };
    let ttl = body["ttl"].as_u64().unwrap_or(1);
    if !address_fits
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
    if let Err(unknown) = known(&account, &zone) {
        return unknown;
    }
    let before = account.records.len();
    account.records.retain(|r| !(r.zone == zone && r.id == id));
    match account.records.len() < before && !account.removed_elsewhere {
        true => ok(json!({"id": id}), None),
        false => failed(StatusCode::NOT_FOUND, 81044, "Record does not exist."),
    }
}

async fn serve(account: Shared) -> String {
    let app = Router::new()
        .route("/client/v4/zones", get(zones))
        .route("/client/v4/zones/{zone}/dns_records", get(list).post(create))
        .route("/client/v4/zones/{zone}/dns_records/{id}", delete(remove))
        .with_state(account);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}/client/v4", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await });
    base
}

fn run<F: std::future::Future>(future: F) -> F::Output {
    tokio::runtime::Builder::new_multi_thread().enable_all().build().unwrap().block_on(future)
}

fn account(zones: &[(&str, &str)]) -> Shared {
    let zones = zones.iter().map(|(id, name)| ((*id).to_owned(), (*name).to_owned())).collect();
    Arc::new(Mutex::new(Account { zones, page_size: 5000, ..Account::default() }))
}

async fn make() -> (Cloudflare, Shared) {
    let account = account(&[("z-weft", "weft.test"), ("z-other", "other.test")]);
    (Cloudflare::at(&serve(Arc::clone(&account)).await, TOKEN, &["weft.test"]), account)
}

weft_testkit::dns_contract!(async make(), run);

fn at(addresses: &[&str]) -> BTreeSet<IpAddr> {
    addresses.iter().map(|a| a.parse().unwrap()).collect()
}

fn someone_elses(id: &str, kind: &str, name: &str, content: &str, comment: &str) -> Stored {
    let zone = "z-weft".to_owned();
    let (kind, name, content, comment) =
        (kind.to_owned(), name.to_owned(), content.to_owned(), comment.to_owned());
    Stored { id: id.to_owned(), zone, kind, name, content, ttl: 300, proxied: true, comment }
}

#[test]
fn leaves_every_record_it_did_not_make() {
    run(async {
        let (dns, account) = make().await;
        let theirs = vec![
            someone_elses("www", "A", "www.weft.test", "192.0.2.1", ""),
            someone_elses("mine", "A", "shop.weft.test", "192.0.2.2", "the owner's own"),
            someone_elses("spf", "TXT", "shop.weft.test", "v=spf1 -all", MARK),
        ];
        account.lock().unwrap().records.clone_from(&theirs);
        dns.publish("shop.weft.test", &at(&["198.51.100.7"])).await.unwrap();
        let ours = [("shop.weft.test".to_owned(), at(&["198.51.100.7"]))];
        assert_eq!(dns.published().await.unwrap().into_iter().collect::<Vec<_>>(), ours);
        dns.publish("shop.weft.test", &BTreeSet::new()).await.unwrap();
        assert_eq!(account.lock().unwrap().records, theirs, "nothing of the owner's is changed or removed");
    });
}

#[test]
fn makes_dns_only_records_that_resolvers_keep_for_a_minute() {
    run(async {
        let (dns, account) = make().await;
        dns.publish("Shop.Weft.Test.", &at(&["198.51.100.7", "2001:db8::7"])).await.unwrap();
        let records = account.lock().unwrap().records.clone();
        let made: Vec<(&str, &str, &str, u64, bool, &str)> = records
            .iter()
            .map(|r| {
                (r.kind.as_str(), r.name.as_str(), r.content.as_str(), r.ttl, r.proxied, r.comment.as_str())
            })
            .collect();
        assert_eq!(
            made,
            [
                ("A", "shop.weft.test", "198.51.100.7", 60, false, MARK),
                ("AAAA", "shop.weft.test", "2001:db8::7", 60, false, MARK)
            ]
        );
    });
}

#[test]
fn finds_the_zone_that_holds_each_domain_and_reads_a_shared_zone_once() {
    run(async {
        let account = account(&[("z-example", "example.test")]);
        let base = serve(Arc::clone(&account)).await;
        let dns = Cloudflare::at(&base, TOKEN, &["apps.example.test", "preview.apps.example.test"]);
        dns.publish("shop.apps.example.test", &at(&["198.51.100.7"])).await.unwrap();
        dns.publish("main--shop.preview.apps.example.test", &at(&["198.51.100.8"])).await.unwrap();
        let mut left_behind = someone_elses("old", "A", "old.example.test", "192.0.2.9", MARK);
        left_behind.zone = "z-example".into();
        account.lock().unwrap().records.push(left_behind);
        let published: Vec<_> = dns.published().await.unwrap().into_iter().collect();
        let expected = [
            ("main--shop.preview.apps.example.test".to_owned(), at(&["198.51.100.8"])),
            ("shop.apps.example.test".to_owned(), at(&["198.51.100.7"])),
        ];
        assert_eq!(published, expected, "only names under Weft's domains, each once");
    });
}

#[test]
fn reads_every_page_of_a_long_list() {
    run(async {
        let (dns, account) = make().await;
        account.lock().unwrap().page_size = 2;
        for n in 1..=5 {
            dns.publish(&format!("app{n}.weft.test"), &at(&["198.51.100.7"])).await.unwrap();
        }
        assert_eq!(dns.published().await.unwrap().len(), 5);
    });
}

#[test]
fn takes_a_change_another_control_plane_made_a_moment_before() {
    run(async {
        let (dns, account) = make().await;
        let mut made_elsewhere = someone_elses("elsewhere1", "A", "shop.weft.test", "198.51.100.7", MARK);
        made_elsewhere.ttl = 60;
        account.lock().unwrap().records.push(made_elsewhere);
        account.lock().unwrap().lists_lag = true;
        dns.publish("shop.weft.test", &at(&["198.51.100.7"])).await.unwrap();
        account.lock().unwrap().lists_lag = false;
        account.lock().unwrap().removed_elsewhere = true;
        dns.publish("shop.weft.test", &BTreeSet::new()).await.unwrap();
    });
}

#[test]
fn says_the_token_was_refused_and_what_it_needs() {
    run(async {
        let (_, account) = make().await;
        let dns = Cloudflare::at(&serve(account).await, "not-the-token", &["weft.test"]);
        let Err(DnsError::Refused(why)) = dns.published().await else { panic!("a wrong token is refused") };
        assert!(why.contains("Authentication error (10000)") && why.contains("Zone → DNS → Edit"), "{why}");
    });
}

#[test]
fn says_when_no_zone_it_can_see_holds_a_domain() {
    run(async {
        let (_, account) = make().await;
        let dns = Cloudflare::at(&serve(account).await, TOKEN, &["weft.example"]);
        let Err(DnsError::Refused(why)) = dns.published().await else { panic!("no zone holds weft.example") };
        assert!(why.contains("no zone holding weft.example"), "{why}");
    });
}

#[test]
fn refuses_a_name_outside_its_domains_and_the_domain_itself() {
    run(async {
        let (dns, account) = make().await;
        for name in ["shop.other.test", "weft.test", "notweft.test"] {
            let refused = dns.publish(name, &at(&["198.51.100.7"])).await;
            assert!(matches!(refused, Err(DnsError::Refused(_))), "{name}: {refused:?}");
        }
        assert!(account.lock().unwrap().records.is_empty());
    });
}

#[test]
fn is_unavailable_when_cloudflare_cannot_be_reached() {
    run(async {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let closed = format!("http://{}/client/v4", listener.local_addr().unwrap());
        drop(listener);
        let dns = Cloudflare::at(&closed, TOKEN, &["weft.test"]);
        assert!(matches!(dns.published().await, Err(DnsError::Unavailable(_))));
    });
}
