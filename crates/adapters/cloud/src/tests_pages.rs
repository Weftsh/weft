//! Lists answered in pages, as each provider answers one however many are asked for a page: DigitalOcean with the next
//! page's address (docs.digitalocean.com/reference/api, "links"), Hetzner with its number and Vultr with a cursor (as
//! their own clients, hcloud-go's `Pagination` and govultr's `Meta`, read them).

use std::collections::HashMap;

use axum::extract::Query;
use axum::http::StatusCode;
use axum::routing::get;
use axum::{Json, Router};
use serde_json::{Value, json};
use weft_ports::{ComputeProvider, ProviderError};
use weft_reach::Trust;

use super::{Hetzner, run, serve};

/// The query a stand-in was asked.
pub(super) type Asked = HashMap<String, String>;

/// `all`, a JSON array, from `start`: `most` of it, whether more follows, and how much there is.
fn from(all: &Value, start: usize, most: usize) -> (Vec<Value>, bool, usize) {
    let all = all.as_array().unwrap();
    (all.iter().skip(start).take(most).cloned().collect(), start + most < all.len(), all.len())
}

fn number(asked: &Asked) -> usize {
    asked.get("page").and_then(|page| page.parse().ok()).unwrap_or(1).max(1)
}

pub(super) fn digitalocean(key: &str, all: &Value, most: usize, asked: &Asked) -> Value {
    let page = number(asked);
    let (here, more, total) = from(all, (page - 1) * most, most);
    let next = format!("https://api.digitalocean.com/v2/{key}?page={}&per_page={most}", page + 1);
    let links = if more { json!({"pages": {"next": next}}) } else { json!({}) };
    json!({ key: here, "links": links, "meta": {"total": total} })
}

pub(super) fn hetzner(key: &str, all: &Value, most: usize, asked: &Asked) -> Value {
    let page = number(asked);
    let (here, more, total) = from(all, (page - 1) * most, most);
    let next = more.then_some(page + 1);
    json!({ key: here, "meta": {"pagination": {"page": page, "per_page": most, "next_page": next,
            "total_entries": total}} })
}

/// A cursor is opaque, and holds characters a URL gives a meaning of its own.
pub(super) fn vultr(key: &str, all: &Value, most: usize, asked: &Asked) -> Value {
    let cursor = |start: usize| format!("bmV4+dF9f/{start}==");
    let start = asked
        .get("cursor")
        .map_or(0, |given| (0..1000).find(|n| &cursor(*n) == given).expect("a cursor as it was given"));
    let (here, more, total) = from(all, start, most);
    let next = if more { cursor(start + most) } else { String::new() };
    json!({ key: here, "meta": {"total": total, "links": {"next": next, "prev": ""}} })
}

/// What Hetzner's stand-in answers to one page of the servers after another.
async fn listed(answer: fn(usize) -> (StatusCode, Json<Value>)) -> Result<usize, ProviderError> {
    let app = Router::new()
        .route("/v1/servers", get(move |Query(asked): Query<Asked>| async move { answer(number(&asked)) }));
    Hetzner::at(&serve(app).await, &Trust::default())
        .list("provider-token", "weft")
        .await
        .map(|listed| listed.len())
}

fn one_server(next_page: Option<usize>) -> (StatusCode, Json<Value>) {
    let server = json!({"id": 1, "name": "weft-srv-1", "datacenter": {"location": {"name": "fra1"}}});
    (StatusCode::OK, Json(json!({"servers": [server], "meta": {"pagination": {"next_page": next_page}}})))
}

/// Read as the servers of its first page alone, every other would pass for never made, and be billed for nothing.
#[test]
fn is_no_list_when_one_of_its_pages_does_not_come() {
    run(async {
        let cut = listed(|page| match page {
            1 => one_server(Some(2)),
            _ => (StatusCode::BAD_GATEWAY, Json(json!({"error": {"message": "try again"}}))),
        });
        let cut = cut.await;
        assert!(matches!(cut, Err(ProviderError::Unavailable(_))), "{cut:?}");
        assert_eq!(listed(|page| one_server((page == 1).then_some(2))).await.unwrap(), 2, "each page it has");
        let endless = listed(|page| one_server(Some(page + 1))).await;
        assert!(matches!(endless, Err(ProviderError::Unavailable(_))), "{endless:?}");
    });
}
