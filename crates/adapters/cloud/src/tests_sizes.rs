//! The sizes each provider offers in a region, as each provider's documentation shows them, against stand-ins.

use axum::extract::Query;
use axum::http::{HeaderMap, StatusCode};
use axum::routing::get;
use axum::{Json, Router};
use serde_json::{Value, json};
use weft_ports::{ComputeProvider, ProviderError};
use weft_reach::Trust;

use super::{DigitalOcean, Hetzner, Vultr, allowed, pages, run, serve};

fn answer(headers: &HeaderMap, body: Value) -> (StatusCode, Json<Value>) {
    if allowed(headers) {
        (StatusCode::OK, Json(body))
    } else {
        (StatusCode::UNAUTHORIZED, Json(json!({"message": "Unable to authenticate you"})))
    }
}

fn shown(sizes: &[weft_ports::OfferedSize]) -> Vec<(String, u32, u32, u32, Option<String>)> {
    sizes
        .iter()
        .map(|s| (s.slug.clone(), s.vcpus, s.memory_mb, s.disk_gb, s.price.as_ref().map(|p| p.words())))
        .collect()
}

fn row(slug: &str, vcpus: u32, mb: u32, disk: u32, price: &str) -> (String, u32, u32, u32, Option<String>) {
    (slug.to_owned(), vcpus, mb, disk, Some(price.to_owned()))
}

#[test]
fn digitalocean_lists_the_sizes_it_makes_in_the_region_smallest_first() {
    run(async {
        let app = Router::new().route(
            "/v2/sizes",
            get(|headers: HeaderMap, Query(asked): Query<pages::Asked>| async move {
                answer(
                    &headers,
                    pages::digitalocean("sizes", &json!([
                        {"slug": "s-4vcpu-8gb", "vcpus": 4, "memory": 8192, "disk": 160, "price_monthly": 48.0,
                         "regions": ["nyc1", "fra1"], "available": true},
                        {"slug": "s-1vcpu-1gb", "vcpus": 1, "memory": 1024, "disk": 25, "price_monthly": 6.0,
                         "regions": ["nyc1", "fra1"], "available": true},
                        {"slug": "s-2vcpu-4gb", "vcpus": 2, "memory": 4096, "disk": 80, "price_monthly": 24.0,
                         "regions": ["nyc1", "fra1"], "available": true},
                        {"slug": "s-8vcpu-16gb", "vcpus": 8, "memory": 16384, "disk": 320, "price_monthly": 96.0,
                         "regions": ["nyc1"], "available": true},
                        {"slug": "s-2vcpu-2gb", "vcpus": 2, "memory": 2048, "disk": 60, "price_monthly": 18.0,
                         "regions": ["fra1"], "available": false},
                    ]), 2, &asked),
                )
            }),
        );
        let provider = DigitalOcean::at(&serve(app).await, &Trust::default());
        let sizes = provider.sizes("provider-token", "fra1").await.unwrap();
        assert_eq!(
            shown(&sizes),
            [
                row("s-1vcpu-1gb", 1, 1024, 25, "$6.00"),
                row("s-2vcpu-4gb", 2, 4096, 80, "$24.00"),
                row("s-4vcpu-8gb", 4, 8192, 160, "$48.00"),
            ],
            "only those made in fra1 and available just now"
        );
        assert!(provider.sizes("provider-token", "atlantis").await.unwrap().is_empty());
        let refused = provider.sizes("wrong", "fra1").await;
        assert!(matches!(refused, Err(ProviderError::Refused(_))), "{refused:?}");
    });
}

#[test]
fn hetzner_lists_the_x86_server_types_it_offers_in_the_location_with_their_gross_prices() {
    run(async {
        let app = Router::new()
            .route(
                "/v1/server_types",
                get(|headers: HeaderMap, Query(asked): Query<pages::Asked>| async move {
                    answer(
                        &headers,
                        pages::hetzner("server_types", &json!([
                            {"name": "cx32", "cores": 4, "memory": 8.0, "disk": 80, "architecture": "x86",
                             "deprecated": false, "deprecation": null,
                             "locations": [{"name": "fsn1", "available": true}, {"name": "nbg1", "available": false}]},
                            {"name": "cx22", "cores": 2, "memory": 4.0, "disk": 40, "architecture": "x86",
                             "deprecated": false, "locations": [{"name": "fsn1", "available": true}]},
                            {"name": "cax11", "cores": 2, "memory": 4.0, "disk": 40, "architecture": "arm",
                             "deprecated": false, "locations": [{"name": "fsn1", "available": true}]},
                            {"name": "cx21", "cores": 2, "memory": 4.0, "disk": 40, "architecture": "x86",
                             "deprecated": true, "locations": [{"name": "fsn1", "available": true}]},
                            {"name": "cpx11", "cores": 2, "memory": 2.0, "disk": 40, "architecture": "x86",
                             "deprecation": {"announced": "2026-01-01"},
                             "locations": [{"name": "fsn1", "available": true}]},
                            {"name": "cx42", "cores": 8, "memory": 16.0, "disk": 160, "architecture": "x86",
                             "locations": [{"name": "nbg1", "available": true}]},
                        ]), 1, &asked),
                    )
                }),
            )
            .route(
                "/v1/pricing",
                get(|headers: HeaderMap| async move {
                    answer(
                        &headers,
                        json!({"pricing": {"currency": "EUR", "server_types": [
                            {"name": "cx22", "prices": [
                                {"location": "fsn1", "price_monthly": {"net": "3.79", "gross": "4.5101"}}]},
                            {"name": "cx32", "prices": [
                                {"location": "fsn1", "price_monthly": {"net": "8.40", "gross": "9.9900"}}]},
                        ]}}),
                    )
                }),
            );
        let provider = Hetzner::at(&serve(app).await, &Trust::default());
        let sizes = provider.sizes("provider-token", "fsn1").await.unwrap();
        assert_eq!(
            shown(&sizes),
            [row("cx22", 2, 4096, 40, "€4.51"), row("cx32", 4, 8192, 80, "€9.99")],
            "no Arm, no deprecated, and cx32 is out of stock in nbg1 only"
        );
        let refused = provider.sizes("wrong", "fsn1").await;
        assert!(matches!(refused, Err(ProviderError::Refused(_))), "{refused:?}");
    });
}

#[test]
fn vultr_lists_the_plans_offered_in_the_region_without_bare_metal() {
    run(async {
        let app = Router::new().route(
            "/v2/plans",
            get(|headers: HeaderMap, Query(asked): Query<pages::Asked>| async move {
                answer(
                    &headers,
                    pages::vultr("plans", &json!([
                        {"id": "vc2-4c-8gb", "vcpu_count": 4, "ram": 8192, "disk": 160, "monthly_cost": 40,
                         "type": "vc2", "locations": ["ewr", "fra"]},
                        {"id": "vc2-2c-4gb", "vcpu_count": 2, "ram": 4096, "disk": 80, "monthly_cost": 20,
                         "type": "vc2", "locations": ["ewr", "fra"]},
                        {"id": "vbm-4c-32gb", "vcpu_count": 4, "ram": 32768, "disk": 480, "monthly_cost": 120,
                         "type": "vbm", "locations": ["ewr"]},
                        {"id": "vc2-8c-16gb", "vcpu_count": 8, "ram": 16384, "disk": 320, "monthly_cost": 80,
                         "type": "vc2", "locations": ["fra"]},
                    ]), 1, &asked),
                )
            }),
        );
        let provider = Vultr::at(&serve(app).await, &Trust::default());
        let sizes = provider.sizes("provider-token", "ewr").await.unwrap();
        assert_eq!(
            shown(&sizes),
            [row("vc2-2c-4gb", 2, 4096, 80, "$20.00"), row("vc2-4c-8gb", 4, 8192, 160, "$40.00")],
        );
        let refused = provider.sizes("wrong", "ewr").await;
        assert!(matches!(refused, Err(ProviderError::Refused(_))), "{refused:?}");
    });
}
