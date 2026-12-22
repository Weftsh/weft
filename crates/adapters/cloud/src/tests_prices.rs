//! Each provider's prices, as its documentation shows them, for the stand-ins in `tests.rs`: the size `small` is
//! offered in `fra1` and priced in each provider's own shape; `large` is offered elsewhere only, and DigitalOcean's
//! `withdrawn` is listed with its regions but made nowhere.

use axum::extract::Query;
use axum::http::{HeaderMap, StatusCode};
use axum::routing::get;
use axum::{Json, Router};
use serde_json::{Value, json};

use super::{allowed, pages};

fn answer(headers: &HeaderMap, body: Value) -> (StatusCode, Json<Value>) {
    if allowed(headers) {
        (StatusCode::OK, Json(body))
    } else {
        (StatusCode::UNAUTHORIZED, Json(json!({"message": "Unable to authenticate you"})))
    }
}

/// DigitalOcean: `GET /v2/sizes`, each size's `price_monthly` in US dollars and the regions it is offered in.
pub(super) fn digitalocean() -> Router {
    Router::new().route(
        "/v2/sizes",
        get(|headers: HeaderMap, Query(asked): Query<pages::Asked>| async move {
            let sizes = json!([
                {"slug": "large", "price_monthly": 96.0, "regions": ["nyc1"], "available": true},
                {"slug": "small", "price_monthly": 24.0, "regions": ["nyc1", "fra1"], "available": true},
                {"slug": "withdrawn", "price_monthly": 12.0, "regions": ["nyc1"], "available": false},
            ]);
            answer(&headers, pages::digitalocean("sizes", &sizes, 1, &asked))
        }),
    )
}

/// Hetzner: `GET /v1/pricing`, the account's currency and each server type's monthly price by location, net and
/// gross, as decimal strings.
pub(super) fn hetzner() -> Router {
    Router::new().route(
        "/v1/pricing",
        get(|headers: HeaderMap| async move {
            answer(&headers, json!({"pricing": {"currency": "EUR", "vat_rate": "19.00", "server_types": [
                {"id": 1, "name": "small", "prices": [
                    {"location": "nbg1", "price_monthly": {"net": "4.0000000000", "gross": "4.7600000000"}},
                    {"location": "fra1", "price_monthly": {"net": "3.7900000000", "gross": "4.5101000000"}},
                ]},
                {"id": 2, "name": "large", "prices": [
                    {"location": "nbg1", "price_monthly": {"net": "15.9000000000", "gross": "18.9210000000"}},
                ]},
            ]}}))
        }),
    )
}

/// Vultr: `GET /v2/plans`, each plan's `monthly_cost` in US dollars and its locations.
pub(super) fn vultr() -> Router {
    Router::new().route(
        "/v2/plans",
        get(|headers: HeaderMap, Query(asked): Query<pages::Asked>| async move {
            let plans = json!([
                {"id": "large", "vcpu_count": 8, "ram": 16384, "monthly_cost": 80, "locations": ["ewr"]},
                {"id": "small", "vcpu_count": 2, "ram": 4096, "monthly_cost": 20, "locations": ["ewr", "fra1"]},
            ]);
            answer(&headers, pages::vultr("plans", &plans, 1, &asked))
        }),
    )
}
