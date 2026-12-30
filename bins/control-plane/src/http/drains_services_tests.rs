//! A drain of a server that marketplace services are on: it names them, and leaves them as they are (decision 2051).

use weft_domain::marketplace::{MarketplaceService, ServiceStatus};
use weft_domain::{AgentReport, EnvTarget};
use weft_ports::{MarketplaceStore, MarketplaceStoreError, NewLink};
use weft_testkit::marketplace_room::holding;

use super::*;

impl Plane {
    /// The agent on `on` says that it runs services, as one that can does at each call.
    async fn runs_services(&self, on: &str) {
        let report = AgentReport { runs_services: true, ..AgentReport::new("0.1.0", Some(4096)) };
        let now = self.state.clock.now();
        assert!(self.state.servers.seen(&server(on), &TeamId::first(), &report, now).await.unwrap());
    }

    async fn places(&self, service: &str, on: &str) -> Result<(), MarketplaceStoreError> {
        let service = MarketplaceService {
            team: TeamId::first(),
            status: ServiceStatus::Running,
            ..holding(service, on, 256)
        };
        self.state.marketplace.create(service).await
    }

    async fn services(&self) -> Vec<MarketplaceService> {
        self.state.marketplace.of_team(&TeamId::first()).await.unwrap()
    }

    async fn asks_of(&self, on: &str, what: &str) -> Value {
        let (status, said) = authed(&self.app, Method::POST, &format!("/v1/servers/{on}/{what}"), None).await;
        assert_eq!(status, StatusCode::OK, "{said}");
        said
    }
}

/// srv_1 runs shop's production, and has `shop-db`, which shop is linked to, and `cache`.
async fn with_services() -> Plane {
    let plane = plane().await;
    plane.runs_services("srv_1").await;
    for service in ["shop-db", "cache"] {
        plane.places(service, "srv_1").await.unwrap();
    }
    let link = NewLink {
        project: shop(&plane).await,
        targets: [EnvTarget::Production].into(),
        variables: Vec::new(),
    };
    let db = holding("shop-db", "srv_1", 256).name;
    plane.state.marketplace.link(&TeamId::first(), &db, link).await.unwrap().unwrap();
    plane
}

#[tokio::test]
async fn a_drain_names_the_services_on_the_server_and_neither_it_nor_its_end_changes_them() {
    let plane = with_services().await;
    let before = plane.services().await;
    assert_eq!(before.iter().map(|s| s.links.len()).collect::<Vec<_>>(), [0, 1], "shop-db is linked");
    let drained = plane.asks_of("srv_1", "drain").await;
    assert_eq!(drained["services"], json!(["cache", "shop-db"]));
    assert_eq!((&drained["apps"], &drained["moving"]["to"]), (&json!(1), &json!("srv_2")), "{drained}");
    let id = plane.state.servers.moving().await.unwrap().remove(0).id;
    plane.finish(&id).await;
    assert_eq!(plane.listed("srv_1").await["status"], "draining");
    assert_eq!(plane.services().await, before, "shop left, and they did not");
    plane.asks_of("srv_1", "undrain").await;
    assert_eq!(plane.services().await, before);
}

#[tokio::test]
async fn a_server_with_a_service_and_no_apps_is_drained() {
    let plane = plane().await;
    let drained = plane.asks_of("srv_2", "drain").await;
    assert_eq!(drained, json!({"id": "srv_2", "apps": 0}));
    let read: weft_contracts::ServerDrained = serde_json::from_value(drained).unwrap();
    assert!(read.services.is_empty(), "none said reads as none");
    plane.asks_of("srv_2", "undrain").await;
    plane.runs_services("srv_2").await;
    plane.places("shop-db", "srv_2").await.unwrap();
    let drained = plane.asks_of("srv_2", "drain").await;
    assert_eq!(drained, json!({"id": "srv_2", "apps": 0, "services": ["shop-db"]}));
}

/// The store holds it (`a_service_is_written_only_where_its_server_takes_it`): this is that a drain, and its end, are
/// what it goes by.
#[tokio::test]
async fn a_draining_server_takes_no_new_service_until_the_drain_is_stopped() {
    let plane = with_services().await;
    plane.asks_of("srv_1", "drain").await;
    let refused = Err(MarketplaceStoreError::ServerStands(Standing::Draining));
    assert_eq!(plane.places("search", "srv_1").await, refused);
    plane.asks_of("srv_1", "undrain").await;
    assert_eq!(plane.places("search", "srv_1").await, Ok(()));
}
