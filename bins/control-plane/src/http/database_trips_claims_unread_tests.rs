//! A claim while what shop's production serves does not read back, on a real Postgres, from its look on: that holds up
//! shop's deploy, or one whose plan hangs on it, and no other.

use std::sync::Arc;

use axum::Router;
use serde_json::{Value, json};
use weft_adapter_fakes::{FakeStripe, PLAN_PRICE};
use weft_domain::{ProjectId, RevisionStatus, TeamId};
use weft_ports::DeploymentStore as _;

use super::super::super::billing::tests::SECRET;
use super::super::relay::{new_database, run};
use super::super::teams::plane;
use super::ask;
use crate::http::router;
use crate::state::{AppState, Postgres};

const UNREAD: &str = "UPDATE aliases SET previous = ARRAY['no id'] || previous";
const READ: &str = "UPDATE aliases SET previous = previous[2:]";

/// shop, live on srv_1, and blog.
async fn shop_is_live(name: &str, billed: bool) -> (String, AppState<Postgres>, Router) {
    let database = new_database(name).await;
    let mut state = plane(&database).await;
    if billed {
        state = state.with_stripe(Arc::new(FakeStripe::default()), SECRET, PLAN_PRICE);
    }
    let app = router(state.clone());
    for name in ["shop", "blog"] {
        ask(&app, "/v1/projects", json!({"name": name, "repo": "acme/shop"})).await;
    }
    ask(&app, "/v1/projects/shop/deployments", json!({})).await;
    if billed {
        ask(&app, "/v1/projects/blog/deployments", json!({})).await;
    }
    let shop = claimed(&app).await;
    built(&app, &shop).await;
    (database, state, app)
}

/// The job srv_1 is handed.
async fn claimed(app: &Router) -> Value {
    let mut said = ask(app, "/v1/agent/claim", json!({"server": "srv_1", "memory_mb": 65536})).await;
    said["job"].take()
}

/// srv_1 says that `job` is built.
async fn built(app: &Router, job: &Value) {
    let report = format!("/v1/agent/jobs/{}/report", job["id"].as_str().unwrap());
    ask(app, &report, json!({"server": "srv_1", "succeeded": true})).await;
}

async fn id(state: &AppState<Postgres>, project: &str) -> ProjectId {
    state.projects().get(&TeamId::first(), project).await.unwrap().id
}

/// How each deployment of `project`'s stands, the newest first.
async fn stand(state: &AppState<Postgres>, project: &str) -> Vec<RevisionStatus> {
    let project = id(state, project).await;
    let all = state.deployments.revisions(&project).await.unwrap();
    all.into_iter().map(|revision| revision.status).collect()
}

#[tokio::test]
async fn a_look_hands_out_no_deploy_whose_plan_hangs_on_what_does_not_read_back() {
    let (database, state, app) = shop_is_live("claim_unread_plan", true).await;
    // Removed and served still, it is the team's one live app, and blog's deploy waits for a card.
    run(&database, "UPDATE revisions SET removed_at = 1, removed_by = 'ada' WHERE status = 'ready'").await;
    run(&database, UNREAD).await;
    assert_eq!((claimed(&app).await, claimed(&app).await), (Value::Null, Value::Null));
    assert_eq!(stand(&state, "blog").await, [RevisionStatus::Building]);
    run(&database, READ).await;
    assert_eq!(claimed(&app).await, Value::Null);
    assert_eq!(stand(&state, "blog").await, [RevisionStatus::Failed]);
}

#[tokio::test]
async fn a_look_passes_over_a_moving_app_whose_production_does_not_read_back() {
    let (database, state, app) = shop_is_live("claim_unread_move", false).await;
    for name in ["shop", "blog"] {
        ask(&app, &format!("/v1/projects/{name}/deployments"), json!({})).await;
    }
    run(
        &database,
        "INSERT INTO moves (id, team, project, environment, from_server, to_server, memory_mb, phase, cause, \
         booked_at, changed_at) SELECT 'mov_1', 'team_default', project, environment, server, 'srv_2', memory_mb, \
         'booked', 'drain', 1, 1 FROM placements",
    )
    .await;
    run(&database, UNREAD).await;
    let blog = claimed(&app).await;
    assert_eq!(blog["work"]["project"], id(&state, "blog").await.as_str(), "shop's is older");
    built(&app, &blog).await;
    assert_eq!(stand(&state, "blog").await, [RevisionStatus::Ready]);
    assert_eq!(claimed(&app).await, Value::Null);
    assert_eq!(stand(&state, "shop").await, [RevisionStatus::Building, RevisionStatus::Ready]);
    run(&database, READ).await;
    assert_eq!(claimed(&app).await["work"]["project"], id(&state, "shop").await.as_str());
}
