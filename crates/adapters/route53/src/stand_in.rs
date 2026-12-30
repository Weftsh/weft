//! A stand-in for Route 53's API that answers as its documentation says: XML, names in its order (labels
//! reversed), pages, change batches applied whole or not at all, a deletion that must match exactly, and its
//! error answers. It checks a request is signed with the test key; the signatures themselves are held to
//! botocore's in `sigv4`.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use axum::Router;
use axum::body::Bytes;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::routing::{get, post};
use weft_reach::Trust;

use crate::xml::{self, escape};
use crate::{Credentials, Route53};

pub(crate) const KEY_ID: &str = "AKIDWEFTTEST";

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Stored {
    pub(crate) zone: String,
    pub(crate) name: String,
    pub(crate) kind: String,
    pub(crate) ttl: String,
    pub(crate) values: Vec<String>,
}

#[derive(Debug, Default)]
pub(crate) struct Account {
    /// (id, name with its final dot, private).
    pub(crate) zones: Vec<(String, String, bool)>,
    pub(crate) sets: Vec<Stored>,
    pub(crate) page_size: usize,
    pub(crate) batches: usize,
    pub(crate) throttled: bool,
    /// Every list says there is another page, whatever it holds.
    pub(crate) always_another_page: bool,
    /// Another control plane's set, landing just before the next batch arrives, in place of any at its name.
    pub(crate) elsewhere: Option<Stored>,
    /// How many more batches are taken before the API is down; no end with none.
    pub(crate) writes_left: Option<usize>,
    /// How many pages of record sets it was asked for.
    pub(crate) pages_asked: u64,
}

pub(crate) type Shared = Arc<Mutex<Account>>;
type Answer = (StatusCode, String);

fn error(status: StatusCode, code: &str, message: &str) -> Answer {
    let body = format!(
        "<ErrorResponse><Error><Type>Sender</Type><Code>{code}</Code><Message>{}</Message></Error></ErrorResponse>",
        escape(message)
    );
    (status, body)
}

fn invalid_batch(message: &str) -> Answer {
    let body = format!(
        "<InvalidChangeBatch><Messages><Message>{}</Message></Messages></InvalidChangeBatch>",
        escape(message)
    );
    (StatusCode::BAD_REQUEST, body)
}

/// A signed request from the test key, or Route 53's refusal.
fn allowed(account: &Account, headers: &HeaderMap) -> Result<(), Answer> {
    let auth = headers.get("authorization").and_then(|v| v.to_str().ok()).unwrap_or_default();
    let signed = auth.starts_with(&format!("AWS4-HMAC-SHA256 Credential={KEY_ID}/"))
        && auth.contains("/us-east-1/route53/aws4_request")
        && headers.contains_key("x-amz-date");
    match (signed, account.throttled) {
        (false, _) => Err(error(
            StatusCode::FORBIDDEN,
            "InvalidClientTokenId",
            "The security token included in the request is invalid.",
        )),
        (true, true) => Err(error(StatusCode::BAD_REQUEST, "Throttling", "Rate exceeded")),
        (true, false) => Ok(()),
    }
}

/// Route 53's order: by name with its labels reversed, then by kind.
fn order(name: &str, kind: &str) -> (String, String) {
    let reversed: Vec<&str> = name.trim_end_matches('.').split('.').rev().collect();
    (reversed.join("."), kind.to_owned())
}

async fn zones(
    State(account): State<Shared>,
    headers: HeaderMap,
    Query(q): Query<HashMap<String, String>>,
) -> Answer {
    let account = account.lock().unwrap();
    if let Err(refused) = allowed(&account, &headers) {
        return refused;
    }
    let from = order(q.get("dnsname").map_or("", String::as_str), "");
    let mut found: Vec<&(String, String, bool)> =
        account.zones.iter().filter(|(_, n, _)| order(n, "") >= from).collect();
    found.sort_by_key(|(_, name, _)| order(name, ""));
    let shown: String = found
        .iter()
        .take(q.get("maxitems").and_then(|m| m.parse().ok()).unwrap_or(100))
        .map(|(id, name, private)| {
            format!(
                "<HostedZone><Id>/hostedzone/{id}</Id><Name>{name}</Name><CallerReference>r</CallerReference>\
                 <Config><PrivateZone>{private}</PrivateZone></Config></HostedZone>"
            )
        })
        .collect();
    (
        StatusCode::OK,
        format!(
            "<ListHostedZonesByNameResponse><HostedZones>{shown}</HostedZones><IsTruncated>false</IsTruncated></ListHostedZonesByNameResponse>"
        ),
    )
}

fn shown(set: &Stored) -> String {
    let values: String = set
        .values
        .iter()
        .map(|v| format!("<ResourceRecord><Value>{}</Value></ResourceRecord>", escape(v)))
        .collect();
    format!(
        "<ResourceRecordSet><Name>{}</Name><Type>{}</Type><TTL>{}</TTL><ResourceRecords>{values}</ResourceRecords></ResourceRecordSet>",
        set.name, set.kind, set.ttl
    )
}

async fn list(
    State(account): State<Shared>,
    headers: HeaderMap,
    Path(zone): Path<String>,
    Query(q): Query<HashMap<String, String>>,
) -> Answer {
    let mut account = account.lock().unwrap();
    account.pages_asked += 1;
    if let Err(refused) = allowed(&account, &headers) {
        return refused;
    }
    let from = order(q.get("name").map_or("", String::as_str), q.get("type").map_or("", String::as_str));
    let mut sets: Vec<&Stored> =
        account.sets.iter().filter(|s| s.zone == zone && order(&s.name, &s.kind) >= from).collect();
    sets.sort_by_key(|s| order(&s.name, &s.kind));
    let page = q.get("maxitems").and_then(|m| m.parse().ok()).unwrap_or(300).min(account.page_size);
    let next = match sets.get(page).or(sets.last().filter(|_| account.always_another_page)) {
        Some(n) => format!(
            "<IsTruncated>true</IsTruncated><NextRecordName>{}</NextRecordName><NextRecordType>{}</NextRecordType>",
            n.name, n.kind
        ),
        None => "<IsTruncated>false</IsTruncated>".to_owned(),
    };
    let shown: String = sets.iter().take(page).map(|s| shown(s)).collect();
    let body = format!(
        "<ListResourceRecordSetsResponse><ResourceRecordSets>{shown}</ResourceRecordSets>{next}<MaxItems>{page}</MaxItems></ListResourceRecordSetsResponse>"
    );
    (StatusCode::OK, body)
}

async fn change(
    State(account): State<Shared>,
    headers: HeaderMap,
    Path(zone): Path<String>,
    body: Bytes,
) -> Answer {
    let mut account = account.lock().unwrap();
    if let Err(refused) = allowed(&account, &headers) {
        return refused;
    }
    let Some((_, zone_name, _)) = account.zones.iter().find(|(id, _, _)| *id == zone).cloned() else {
        return error(
            StatusCode::NOT_FOUND,
            "NoSuchHostedZone",
            &format!("No hosted zone found with ID: {zone}"),
        );
    };
    match &mut account.writes_left {
        Some(0) => {
            return error(StatusCode::SERVICE_UNAVAILABLE, "ServiceUnavailable", "Service is unavailable");
        }
        Some(left) => *left -= 1,
        None => {}
    }
    if let Some(landed) = account.elsewhere.take() {
        account.sets.retain(|s| !(s.zone == landed.zone && s.name == landed.name && s.kind == landed.kind));
        account.sets.push(landed);
    }
    let request = xml::parse(std::str::from_utf8(&body).unwrap()).unwrap();
    let mut sets = account.sets.clone();
    for change in request.at(&["ChangeBatch", "Changes"]).unwrap().all("Change") {
        let set = change.child("ResourceRecordSet").unwrap();
        let records = set.child("ResourceRecords").into_iter().flat_map(|r| r.all("ResourceRecord"));
        let wanted = Stored {
            zone: zone.clone(),
            name: set.text_of("Name").unwrap().to_owned(),
            kind: set.text_of("Type").unwrap().to_owned(),
            ttl: set.text_of("TTL").unwrap().to_owned(),
            values: records.map(|r| r.text_of("Value").unwrap().to_owned()).collect(),
        };
        if !wanted.name.ends_with(&format!(".{zone_name}"))
            || (wanted.kind == "TXT" && !wanted.values.iter().all(|v| v.starts_with('"')))
        {
            return invalid_batch(&format!(
                "Invalid resource record set [name='{}', type='{}']",
                wanted.name, wanted.kind
            ));
        }
        let at = sets.iter().position(|s| s.zone == zone && s.name == wanted.name && s.kind == wanted.kind);
        match (change.text_of("Action").unwrap(), at) {
            ("DELETE", Some(at)) if sets[at] == wanted => drop(sets.remove(at)),
            ("DELETE", Some(_)) => {
                return invalid_batch(
                    "Tried to delete resource record set but the values provided do not match the current values",
                );
            }
            ("DELETE", None) => {
                return invalid_batch(&format!(
                    "Tried to delete resource record set [name='{}', type='{}'] but it was not found",
                    wanted.name, wanted.kind
                ));
            }
            ("UPSERT", Some(at)) => sets[at] = wanted,
            ("UPSERT" | "CREATE", None) => sets.push(wanted),
            _ => return invalid_batch("Tried to create resource record set but it already exists"),
        }
    }
    account.sets = sets;
    account.batches += 1;
    (StatusCode::OK, "<ChangeResourceRecordSetsResponse><ChangeInfo><Id>/change/C1</Id><Status>PENDING</Status></ChangeInfo></ChangeResourceRecordSetsResponse>".to_owned())
}

pub(crate) async fn serve(account: Shared) -> String {
    let app = Router::new()
        .route("/2013-04-01/hostedzonesbyname", get(zones))
        .route("/2013-04-01/hostedzone/{zone}/rrset", get(list))
        .route("/2013-04-01/hostedzone/{zone}/rrset/", post(change))
        .with_state(account);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await });
    base
}

pub(crate) fn run<F: std::future::Future>(future: F) -> F::Output {
    tokio::runtime::Builder::new_multi_thread().enable_all().build().unwrap().block_on(future)
}

pub(crate) fn key(id: &str) -> Credentials {
    Credentials { access_key_id: id.into(), secret_access_key: "test-secret".into(), session_token: None }
}

pub(crate) fn stored(zone: &str, name: &str, kind: &str, values: &[&str]) -> Stored {
    let values = values.iter().map(|v| (*v).to_owned()).collect();
    Stored { zone: zone.into(), name: name.into(), kind: kind.into(), ttl: "300".into(), values }
}

/// An account whose zones each start, as Route 53's do, with their SOA and NS records.
pub(crate) fn account(zones: &[(&str, &str, bool)]) -> Shared {
    let sets = zones
        .iter()
        .flat_map(|(id, name, _)| {
            [
                stored(
                    id,
                    name,
                    "SOA",
                    &["ns-1.awsdns-00.com. hostmaster.amazon.com. 1 7200 900 1209600 86400"],
                ),
                stored(id, name, "NS", &["ns-1.awsdns-00.com."]),
            ]
        })
        .collect();
    let zones = zones.iter().map(|(id, name, private)| ((*id).into(), (*name).into(), *private)).collect();
    Arc::new(Mutex::new(Account { zones, sets, page_size: 300, ..Account::default() }))
}

pub(crate) async fn make() -> (Route53, Shared) {
    let account = account(&[("ZWEFT", "weft.test.", false), ("ZOTHER", "other.test.", false)]);
    (Route53::at(&serve(Arc::clone(&account)).await, key(KEY_ID), &["weft.test"], &Trust::default()), account)
}
