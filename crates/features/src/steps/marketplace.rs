//! `marketplace.feature`: a service on a server, put into the stores as its server would leave it, since nothing in the
//! catalog can be provisioned yet (decision 0214).

use cucumber::given;
use weft_domain::marketplace::{
    Dump, MarketplaceName, MarketplaceService, ServiceStatus, Sha256Hex, WorkEnd,
};
use weft_domain::{AgentReport, ServerId, TeamId};
use weft_ports::{Clock, MarketplaceStore, ServerStore};
use weft_testkit::marketplace_store::service;

use crate::world::Weft;

/// `at` is the scenario's own clock, which has not moved yet.
#[given(expr = "the service {string} runs on {string}, whose agent last called at {string}")]
async fn a_service_runs_on(world: &mut Weft, name: String, on: String, at: String) {
    let state = world.control_plane.as_ref().expect("the control plane is not running");
    assert_eq!(state.clock.now().to_the_minute(), at);
    there_is(world, &name, &on, ServiceStatus::Running, None).await;
}

#[given(expr = "{string} stopped the service {string}, as {string}")]
async fn its_server_stopped_it(world: &mut Weft, on: String, name: String, why: String) {
    there_is(world, &name, &on, ServiceStatus::Stopped, Some(why)).await;
}

/// The agent of the server `on`, which runs services, calls now.
pub(super) async fn calls(world: &Weft, on: &str) {
    let state = world.control_plane.as_ref().expect("the control plane is not running");
    let (team, server, now) = (TeamId::first(), ServerId::parse(on).unwrap(), state.clock.now());
    let report = AgentReport { runs_services: true, ..AgentReport::new("0.1.0", None) };
    assert!(state.servers.seen(&server, &team, &report, now).await.unwrap());
}

/// The service `name` on the server `on`, whose agent calls now.
async fn there_is(world: &Weft, name: &str, on: &str, status: ServiceStatus, detail: Option<String>) {
    calls(world, on).await;
    let state = world.control_plane.as_ref().expect("the control plane is not running");
    let (team, server) = (TeamId::first(), ServerId::parse(on).unwrap());
    let made = service(team.as_str(), name, "svc_1");
    let made = MarketplaceService { status, server: Some(server), detail, ..made };
    state.marketplace.create(made).await.unwrap();
}

/// Its server says that the backup in hand is made.
#[given(expr = "the service {string} is done with its backup")]
async fn is_done_with_its_backup(world: &mut Weft, name: String) {
    let made = WorkEnd::BackedUp(Dump { bytes: 42, sha256: Sha256Hex::parse(&"a".repeat(64)).unwrap() });
    ended(world, &name, made).await;
}

#[given(expr = "the backup of the service {string} failed, as {string}")]
async fn its_backup_failed(world: &mut Weft, name: String, why: String) {
    ended(world, &name, WorkEnd::Failed(why)).await;
}

/// The server of `name` says how the backup in hand ended.
async fn ended(world: &Weft, name: &str, end: WorkEnd) {
    let state = world.control_plane.as_ref().expect("the control plane is not running");
    let (team, parsed) = (TeamId::first(), MarketplaceName::parse(name).unwrap());
    let found = state.marketplace.find(&team, &parsed).await.unwrap().expect("no such service");
    let work = found.work.expect("no backup in hand").id;
    state.marketplace().work_ended(&team, name, &work, end).await.unwrap().expect("it is over already");
}
