//! Marketplace services on servers, for `remove-server.feature`, `autoscaling.feature` and `moves.feature`: nothing in the catalog can be
//! provisioned yet, so a step puts the service into the store.

use cucumber::{given, then};
use weft_domain::marketplace::MarketplaceService;
use weft_domain::{AgentReport, ServerId, TeamId};
use weft_ports::{MarketplaceStore, ServerStore};

use crate::world::Weft;

#[given(expr = "the marketplace service {word} is on {word}")]
async fn service_on(world: &mut Weft, service: String, server: String) {
    let state = world.control_plane.as_ref().expect("the control plane is not running");
    let (team, on) = (TeamId::first(), ServerId::parse(&server).unwrap());
    let servers = state.servers.list(&team).await.unwrap();
    let record = servers.into_iter().find(|s| s.id == on).expect("its agent has not called in");
    let report = AgentReport { runs_services: true, ..AgentReport::new("0.1.0", record.memory_mb) };
    assert!(state.servers.seen(&on, &team, &report, state.clock.now()).await.unwrap());
    let service = weft_testkit::marketplace_room::holding(&service, &server, 256);
    state.marketplace.create(MarketplaceService { team, ..service }).await.unwrap();
}

#[given(expr = "the marketplace service {word} is on the server Weft made")]
async fn service_on_the_made_server(world: &mut Weft, service: String) {
    let server = super::clouds::created(world);
    service_on(world, service, server).await;
}

#[then(expr = "the marketplace service {word} is still on {word}")]
async fn service_still_on(world: &mut Weft, service: String, server: String) {
    let state = world.control_plane.as_ref().expect("the control plane is not running");
    let services = state.marketplace.of_team(&TeamId::first()).await.unwrap();
    let on = services.iter().find(|s| s.name.as_str() == service).and_then(|s| s.server.as_ref());
    assert_eq!(on.map(ServerId::as_str), Some(server.as_str()));
}
