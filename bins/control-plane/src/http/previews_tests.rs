//! `previews.remove` (decision 0258): what it answers, what the list and the activity log say after it, and that a
//! project taken down stays down.

use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use weft_domain::{BuildEnd, RevisionId, TeamId};
use weft_ports::ActivityStore;

use super::routes::router;
use super::tests::{State, authed, state};

const REMOVE: &str = "/v1/projects/shop/previews/remove";
const DEPLOYS: &str = "/v1/projects/shop/deployments";

/// Shop with a ready deployment of each branch, by their ids.
async fn shop_with(branches: &[&str]) -> (axum::Router, State, Vec<String>) {
    let state = state();
    let app = router(state.clone());
    authed(&app, Method::POST, "/v1/projects", Some(json!({"name": "shop", "repo": "acme/shop"}))).await;
    let shop = state.projects().get(&TeamId::first(), "shop").await.unwrap().id;
    let mut ids = Vec::new();
    for branch in branches {
        let (_, made) = authed(&app, Method::POST, DEPLOYS, Some(json!({"branch": branch}))).await;
        let id = RevisionId::parse(made["id"].as_str().unwrap()).unwrap();
        state.deployments().finish(&shop, &id, BuildEnd::Ready, Vec::new(), None, None).await.unwrap();
        ids.push(id.to_string());
    }
    (app, state, ids)
}

async fn remove(app: &axum::Router, branch: &str) -> (StatusCode, Value) {
    authed(app, Method::POST, REMOVE, Some(json!({"branch": branch}))).await
}

#[tokio::test]
async fn the_list_says_when_and_by_whom_and_leaves_status_and_url_as_they_were() {
    let (app, _, ids) = shop_with(&["main", "feature/login", "feature/login"]).await;
    let (_, before) = authed(&app, Method::GET, DEPLOYS, None).await;
    let (status, done) = remove(&app, "feature/login").await;
    assert_eq!(status, StatusCode::OK);
    let removed = json!([ids[2], ids[1]]);
    assert_eq!(done, json!({"branch": "feature/login", "removed": removed, "kept_for_production": []}));
    let (_, mut after) = authed(&app, Method::GET, DEPLOYS, None).await;
    for row in after.as_array_mut().unwrap().iter_mut().take(2) {
        let row = row.as_object_mut().unwrap();
        assert_eq!(row.remove("removed_at"), Some(json!(1000)));
        assert_eq!(row.remove("removed_by"), Some(json!("the operator's token")));
    }
    assert_eq!(after, before);
}

#[tokio::test]
async fn refuses_what_has_no_preview_and_a_request_that_names_no_branch() {
    let (app, _, _) = shop_with(&["main"]).await;
    for (body, refused) in [
        (json!({"branch": "main"}), StatusCode::CONFLICT),
        (json!({"branch": "feature/nope"}), StatusCode::NOT_FOUND),
        (json!({"branch": ""}), StatusCode::BAD_REQUEST),
        (json!({}), StatusCode::BAD_REQUEST),
    ] {
        let (status, answer) = authed(&app, Method::POST, REMOVE, Some(body.clone())).await;
        assert_eq!(status, refused, "{body}: {answer}");
    }
}

/// The log keeps no body, so the handler names the branch; and what was removed already is not said to be done again.
#[tokio::test]
async fn the_activity_log_names_the_branch_and_says_done_only_once() {
    let (app, state, _) = shop_with(&["feature/login"]).await;
    remove(&app, "feature/login").await;
    remove(&app, "feature/login").await;
    let trail = state.activity.recent(&TeamId::first(), 2).await.unwrap();
    let said: Vec<_> = trail.iter().map(|e| (e.what.as_str(), e.why.as_str(), e.done)).collect();
    let (done, not) =
        (format!("previews.remove {REMOVE}"), format!("previews.remove {REMOVE} (nothing there, not done)"));
    assert_eq!(said, [(not.as_str(), "branch feature/login", false), (&done, "branch feature/login", true)]);
}

#[tokio::test]
async fn a_project_taken_down_has_its_previews_removed_and_stays_down() {
    let (app, _, _) = shop_with(&["feature/login"]).await;
    let down = json!({"reason": "phishing"});
    let (status, answer) = authed(&app, Method::POST, "/v1/abuse/takedowns/shop", Some(down)).await;
    assert_eq!(status, StatusCode::OK, "{answer}");
    let (status, answer) = remove(&app, "feature/login").await;
    assert_eq!((status, answer["removed"].as_array().map(Vec::len)), (StatusCode::OK, Some(1)));
    let (status, _) = authed(&app, Method::POST, DEPLOYS, Some(json!({"branch": "feature/login"}))).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "it is still down");
}
