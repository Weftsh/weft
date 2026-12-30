//! `marketplace.feature`: a service on a server, put into the stores as its server would leave it, since nothing in the
//! catalog can be provisioned yet (decision 0214).

use cucumber::given;
use weft_domain::marketplace::{MarketplaceService, ServiceStatus};
use weft_domain::{AgentReport, ServerId, TeamId};
use weft_ports::{Clock, MarketplaceStore, ServerStore};
use weft_testkit::marketplace_store::service;

use crate::world::Weft;

/// `at` is the scenario's own clock, which has not moved yet.
#[given(expr = "the service {string} runs on {string}, whose agent last called at {string}")]
async fn a_service_runs_on(world: &mut Weft, name: String, on: String, at: String) {
    let state = world.control_plane.as_ref().expect("the control plane is not running");
    let (team, server, now) = (TeamId::first(), ServerId::parse(&on).unwrap(), state.clock.now());
    assert_eq!(now.to_the_minute(), at);
    let report = AgentReport { runs_services: true, ..AgentReport::new("0.1.0", None) };
    assert!(state.servers.seen(&server, &team, &report, now).await.unwrap());
    let made = service(team.as_str(), &name, "svc_1");
    let made = MarketplaceService { status: ServiceStatus::Running, server: Some(server), ..made };
    state.marketplace.create(made).await.unwrap();
}
