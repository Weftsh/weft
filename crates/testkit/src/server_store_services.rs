//! The `ServerStore` contract for the marketplace services on a server, which keep it from being retired
//! (`NoneOnARetiredServer` in `specs/tla/ServiceRuns.tla`):
//! `weft_testkit::server_services_contract!(((services, servers), guard))`, the two over one database.

use weft_domain::Standing;
use weft_domain::marketplace::MarketplaceService;
use weft_ports::{Deletes, GoneServices, MarketplaceStore, ServerStore};

use crate::marketplace_room::{calls, holding};
use crate::marketplace_store::{name, team};
use crate::server_store::{ours, server};

/// One that was deleted keeps no server, though the server has yet to remove it: that one may never answer again.
pub async fn retires_no_server_a_service_is_on((services, servers): &(impl GoneServices, impl ServerStore)) {
    let on = server("srv_1");
    calls(servers, "srv_1", &ours(), None, true).await;
    calls(servers, "srv_2", &ours(), None, true).await;
    for (service, on) in [("shop-db", "srv_1"), ("cache", "srv_1"), ("other", "srv_2")] {
        services.create(holding(service, on, 1)).await.unwrap();
    }
    assert!(servers.stand(&on, Standing::Active, Standing::Draining, false).await.unwrap());
    for service in ["shop-db", "cache"] {
        assert!(!servers.retire(&on).await.unwrap(), "{service} is on it");
        assert!(!servers.retired(&on).await.unwrap(), "{service} is on it");
        services.delete(&ours(), &name(service), Deletes::Any).await.unwrap().unwrap();
    }
    assert_eq!(services.to_remove(&ours(), &on).await.unwrap().len(), 2, "it has yet to remove both");
    assert!(servers.retire(&on).await.unwrap(), "and is not kept for them, nor for one on another server");
}

/// `NoDrainOfServices` in `specs/tla/Autoscaler.tla`: also where the service came after the autoscaler looked. A person may
/// drain it, and so may the autoscaler once the service is deleted.
pub async fn the_autoscaler_drains_no_server_a_service_is_on(
    (services, servers): &(impl MarketplaceStore, impl ServerStore),
) {
    let (on, active, drains) = (server("srv_1"), Standing::Active, Standing::Draining);
    calls(servers, "srv_1", &ours(), None, true).await;
    calls(servers, "srv_2", &ours(), None, true).await;
    services.create(holding("other", "srv_2", 1)).await.unwrap();
    let looked = servers.list(&ours()).await.unwrap();
    assert_eq!(looked.iter().find(|s| s.id == on).unwrap().services_mb, 0, "none is there at the look");
    services.create(holding("shop-db", "srv_1", 1)).await.unwrap();
    assert!(!servers.stand(&on, active, drains, true).await.unwrap(), "one came before the drain");
    let stands = servers.list(&ours()).await.unwrap().into_iter().find(|s| s.id == on).unwrap().standing;
    assert_eq!(stands, active);
    assert!(servers.stand(&on, active, drains, false).await.unwrap(), "a person drains it");
    assert!(servers.stand(&on, drains, active, true).await.is_ok_and(|ended| !ended), "a person's drain");
    assert!(servers.stand(&on, drains, active, false).await.unwrap());
    services.delete(&ours(), &name("shop-db"), Deletes::Any).await.unwrap().unwrap();
    assert!(servers.stand(&on, active, drains, true).await.unwrap(), "nor for one on another server");
}

pub async fn names_the_services_on_a_teams_server(
    (services, servers): &(impl MarketplaceStore, impl ServerStore),
) {
    calls(servers, "srv_1", &ours(), None, true).await;
    calls(servers, "srv_2", &ours(), None, true).await;
    calls(servers, "srv_theirs", &team("team_b"), None, true).await;
    for (service, on) in [("shop1", "srv_1"), ("shop-db", "srv_1"), ("cache", "srv_1"), ("other", "srv_2")] {
        services.create(holding(service, on, 1)).await.unwrap();
    }
    services.create(MarketplaceService { server: None, ..holding("nowhere", "srv_1", 1) }).await.unwrap();
    let theirs = holding("theirs", "srv_theirs", 1);
    services.create(MarketplaceService { team: team("team_b"), ..theirs }).await.unwrap();
    services.delete(&ours(), &name("cache"), Deletes::Any).await.unwrap().unwrap();
    for (of, on, named) in [
        (ours(), "srv_1", vec![name("shop-db"), name("shop1")]),
        (team("team_b"), "srv_1", vec![]),
        (team("team_b"), "srv_theirs", vec![name("theirs")]),
        (ours(), "srv_none", vec![]),
    ] {
        assert_eq!(servers.services_on(&of, &server(on)).await, Ok(named), "{of} {on}");
    }
}

#[macro_export]
macro_rules! server_services_contract {
    (async $make:expr, $run:path) => {
        mod server_services_contract {
            #[allow(unused_imports)]
            use super::*;
            $crate::__contract_cases!(server_store_services; async $make, $run;
                retires_no_server_a_service_is_on, the_autoscaler_drains_no_server_a_service_is_on,
                names_the_services_on_a_teams_server);
        }
    };
    ($make:expr) => {
        mod server_services_contract {
            #[allow(unused_imports)]
            use super::*;
            $crate::__contract_cases!(server_store_services; sync $make;
                retires_no_server_a_service_is_on, the_autoscaler_drains_no_server_a_service_is_on,
                names_the_services_on_a_teams_server);
        }
    };
}
