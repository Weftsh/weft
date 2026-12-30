//! `marketplace.feature`'s links: services that run and whose passwords open, put into the store as in `marketplace`.

use cucumber::given;
use weft_application::password_context;
use weft_domain::marketplace::{MarketplaceService, ServiceStatus};
use weft_domain::{ServerId, TeamId};
use weft_ports::MarketplaceStore;
use weft_testkit::marketplace_store::service;

use crate::world::Weft;

#[given(expr = "the services {string} and {string} run on {string}")]
async fn two_services_run_on(world: &mut Weft, one: String, two: String, on: String) {
    let state = world.control_plane.as_ref().expect("the control plane is not running");
    let team = TeamId::first();
    super::marketplace::calls(world, &on).await;
    for (name, id) in [(one, "svc_1"), (two, "svc_2")] {
        let made = service(team.as_str(), &name, id);
        let made = MarketplaceService {
            status: ServiceStatus::Running,
            server: Some(ServerId::parse(&on).unwrap()),
            sealed_password: state.sealer.seal("made-up", &password_context(&made.id)),
            ..made
        };
        state.marketplace.create(made).await.unwrap();
    }
}
