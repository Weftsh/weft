//! A server's services on a real Postgres: what a team is to have for their trips to be counted, and what a server is told
//! while one of them is deleted.

use axum::http::{Method, header};
use serde_json::{Value, json};
use weft_application::marketplace::password_context;
use weft_domain::marketplace::{MarketplaceService, ServiceStatus};
use weft_domain::{ServerId, TeamId};
use weft_ports::MarketplaceStore;
use weft_testkit::marketplace_store::service;

use super::super::super::session_tests::send;
use super::super::claim_places::{until, waiting_for};
use super::super::relay::{Client, new_database, run};
use super::super::teams;
use super::SERVER;
use crate::http::router;
use crate::state::{AppState, Postgres};

pub(super) const PATH: &str = "/v1/agent/services";

/// Has `SERVER` run `many` services.
pub(super) async fn with_services(database: &str, state: &AppState<Postgres>, many: usize) {
    run(database, &format!("UPDATE servers SET runs_services = true WHERE id = '{SERVER}'")).await;
    for i in 0..many {
        let made = service("team_octocat", &format!("db-{i}"), &format!("svc_octocat_{i}"));
        let running = MarketplaceService {
            status: ServiceStatus::Running,
            server: Some(ServerId::parse(SERVER).unwrap()),
            sealed_password: state.sealer.seal("pw", &password_context(&made.id)),
            ..made
        };
        state.marketplace.create(running).await.unwrap();
    }
}

/// What `SERVER` says of all its services each minute.
pub(super) async fn said(state: &AppState<Postgres>) -> Value {
    let services = state.marketplace.of_team(&TeamId::parse("team_octocat").unwrap()).await.unwrap();
    let running = json!({"is": "running", "port": 20001});
    let said = services.iter().map(|service| json!({"id": service.id.as_str(), "state": running}));
    json!({"server": SERVER, "services": said.collect::<Vec<_>>()})
}

/// `must-fail-order` in `specs/tla/ServiceRuns.md`: told both to run one and to remove it, a server could say that it is
/// gone and then make it again. The deleted ones are read first, which waits here until the delete is done.
#[tokio::test]
async fn a_service_deleted_while_its_server_asks_is_never_both_to_run_and_to_remove() {
    let database = new_database("agent_services").await;
    let state = teams::plane(&database).await;
    teams::two_teams(&state, 1).await;
    with_services(&database, &state, 2).await;
    let mut holds = Client::connect(&database).await;
    holds.send(&[(b'Q', "BEGIN; LOCK TABLE marketplace_gone IN ACCESS EXCLUSIVE MODE\0")]).await;
    let (app, key) = (router(state.clone()), teams::key_of(&state, SERVER));
    let asks =
        tokio::spawn(
            async move { send(&app, Method::GET, PATH, &[(header::AUTHORIZATION, &key)], None).await },
        );
    until(&database, &waiting_for("l.relation = 'marketplace_gone'::regclass"), 1).await;
    let deletes = format!(
        "INSERT INTO marketplace_gone (service, team, server) VALUES ('svc_octocat_0', 'team_octocat', '{SERVER}'); \
         DELETE FROM marketplace_services WHERE id = 'svc_octocat_0'; COMMIT\0"
    );
    holds.send(&[(b'Q', &deletes)]).await;
    let told: Value = serde_json::from_slice(&asks.await.unwrap().body).unwrap();
    let left = state.marketplace.of_team(&TeamId::parse("team_octocat").unwrap()).await.unwrap();
    assert_eq!(left.len(), 1, "it was deleted meanwhile");
    let to_run: Vec<_> =
        told["services"].as_array().unwrap().iter().map(|one| one["id"].as_str().unwrap()).collect();
    assert_eq!((to_run, &told["deleted"]), (vec!["svc_octocat_1"], &json!(["svc_octocat_0"])));
}
