//! Deploys through the API: a build before it serves, the deployments listed, promote and rollback.

use axum::http::{Method, StatusCode};

use serde_json::json;
use weft_domain::alias::MOST_PASSED_OVER;
use weft_domain::{BuildEnd, Removed, RevisionId, RevisionStatus, TeamId, Timestamp};
use weft_ports::DeploymentStore;

use super::routes::router;
use super::tests::{authed, project_with_builds, state};

#[tokio::test]
async fn starts_a_deploy_that_builds_before_it_serves() {
    let (app, _) = project_with_builds(&[]).await;
    let (status, body) = authed(&app, Method::POST, "/v1/projects/shop/deployments", None).await;
    assert_eq!(status, StatusCode::ACCEPTED);
    assert_eq!(body["id"], "rev_2");
    assert_eq!(body["branch"], "main");
    assert_eq!(body["status"], "building");
    assert_eq!(body["production"], false);
    assert_eq!(body["url"], "https://main--shop-1757ems0.preview.test");
    assert_eq!(body["created_at"], 1000);
    assert_eq!(body["timeline"]["kind"], "deploy");
    assert_eq!(body["timeline"]["steps"][0]["id"], "clone");
    assert_eq!(body["timeline"]["steps"][0]["state"], "active");
}

#[tokio::test]
async fn lists_deployments_and_marks_the_one_production_serves() {
    let (app, ids) = project_with_builds(&[("main", true), ("feature/login", true)]).await;
    let (_, list) = authed(&app, Method::GET, "/v1/projects/shop/deployments", None).await;
    assert_eq!(list[0]["url"], "https://feature-login--shop-1757ems0.preview.test");
    assert_eq!((list[0]["production"].as_bool(), list[1]["production"].as_bool()), (Some(false), Some(true)));
    assert_eq!(list[1]["id"], ids[0].as_str());
    assert_eq!(list[1]["url"], "https://shop-1757ems0.weft.test");
    // Ready timelines omit finished_at / elapsed / env chips so the dashboard never ticks from list-poll time.
    let ready = &list[1];
    assert_eq!(ready["status"], "ready");
    assert!(ready["timeline"]["finished_at"].is_null(), "{ready}");
    assert!(ready["timeline"].get("elapsed").is_none(), "{ready}");
    assert!(ready["timeline"].get("chips").is_none(), "{ready}");
}

#[tokio::test]
async fn lists_projects_with_what_production_serves_and_the_build_after_it() {
    let (app, ids) = project_with_builds(&[("main", true), ("main", false)]).await;
    let (_, list) = authed(&app, Method::GET, "/v1/projects", None).await;
    assert_eq!(list[0]["production"]["id"], ids[0].as_str());
    assert_eq!(list[0]["production"]["url"], "https://shop-1757ems0.weft.test");
    assert_eq!(
        (list[0]["newest"]["id"].as_str(), list[0]["newest"]["status"].as_str()),
        (Some(ids[1].as_str()), Some("failed"))
    );
    let (_, one) = authed(&app, Method::GET, "/v1/projects/shop", None).await;
    assert_eq!(one["production"], list[0]["production"]);
    assert_eq!(one["newest"], list[0]["newest"]);
}

#[tokio::test]
async fn says_nothing_of_a_newest_build_when_production_serves_it() {
    let (app, _) = project_with_builds(&[("main", true)]).await;
    let (_, list) = authed(&app, Method::GET, "/v1/projects", None).await;
    assert!(list[0]["production"].is_object());
    assert!(list[0].get("newest").is_none(), "{list}");
    let (app, _) = project_with_builds(&[]).await;
    let (_, list) = authed(&app, Method::GET, "/v1/projects", None).await;
    assert!(list[0].get("production").is_none() && list[0].get("newest").is_none(), "{list}");
}

/// The store keeps that a build is ready before production moves to it: who reads between the two is told that it is
/// still to go live, so that they ask again (`specs/tla/GoingLive.tla`).
#[tokio::test]
async fn says_that_a_ready_build_is_still_to_go_live_until_production_has_moved_to_it() {
    let state = state();
    let app = router(state.clone());
    authed(&app, Method::POST, "/v1/projects", Some(json!({"name": "shop", "repo": "acme/shop"}))).await;
    let shop = state.projects().get(&TeamId::first(), "shop").await.unwrap().id;
    let deploys = "/v1/projects/shop/deployments";
    let read = async || {
        let (_, list) = authed(&app, Method::GET, deploys, None).await;
        let (_, projects) = authed(&app, Method::GET, "/v1/projects", None).await;
        (list[0].clone(), projects[0].clone())
    };
    for branch in ["feature/x", "main"] {
        let (_, made) = authed(&app, Method::POST, deploys, Some(json!({"branch": branch}))).await;
        let id = RevisionId::parse(made["id"].as_str().unwrap()).unwrap();
        assert!(read().await.0.get("going_live").is_none(), "it is building");
        let ready = state.deployments.set_status(&shop, &id, RevisionStatus::Ready, None, vec![], None, None);
        ready.await.unwrap();
        let (deployment, project) = read().await;
        assert_eq!((&deployment["status"], &deployment["production"]), (&json!("ready"), &json!(false)));
        let going = (branch == "main").then_some(&json!(true)).cloned();
        assert_eq!(deployment.get("going_live"), going.as_ref(), "{deployment}");
        assert_eq!(project["newest"].get("going_live"), going.as_ref(), "{project}");
        state.deployments().finish(&shop, &id, BuildEnd::Ready, Vec::new(), None, None).await.unwrap();
        let (deployment, project) = read().await;
        assert_eq!(deployment["production"], json!(branch == "main"));
        assert!(deployment.get("going_live").is_none(), "{deployment}");
        assert_eq!(project.get("production").is_some(), branch == "main", "{project}");
    }
    // One that a person's rollback holds back is ready, and goes nowhere by itself.
    authed(&app, Method::POST, deploys, None).await;
    let (made, _) = read().await;
    let id = RevisionId::parse(made["id"].as_str().unwrap()).unwrap();
    state.deployments().finish(&shop, &id, BuildEnd::Ready, Vec::new(), None, None).await.unwrap();
    authed(&app, Method::POST, "/v1/projects/shop/rollback", None).await;
    let (_, made) = authed(&app, Method::POST, deploys, None).await;
    let id = RevisionId::parse(made["id"].as_str().unwrap()).unwrap();
    state.deployments().finish(&shop, &id, BuildEnd::Ready, Vec::new(), None, None).await.unwrap();
    let (deployment, project) = read().await;
    assert_eq!((&deployment["status"], &deployment["production"]), (&json!("ready"), &json!(false)));
    assert!(deployment.get("going_live").is_none() && project["newest"].get("going_live").is_none());
}

/// An alias remembers so many builds as passed over and no more. One older than all of those is left where it is as they
/// are: it is not said to be on its way for ever, and its end told again moves nothing. One still building as the person
/// promoted was not passed over: it goes live, and is said to until it has.
#[tokio::test]
async fn says_of_no_build_a_person_passed_over_that_it_is_still_to_go_live() {
    let state = state();
    let app = router(state.clone());
    authed(&app, Method::POST, "/v1/projects", Some(json!({"name": "shop", "repo": "acme/shop"}))).await;
    let shop = state.projects().get(&TeamId::first(), "shop").await.unwrap().id;
    let deploys = "/v1/projects/shop/deployments";
    let going = async || {
        let (_, list) = authed(&app, Method::GET, deploys, None).await;
        let on_its_way = |d: &&serde_json::Value| d.get("going_live").is_some();
        list.as_array().unwrap().iter().filter(on_its_way).map(|d| d["id"].clone()).collect::<Vec<_>>()
    };
    let ready = async |id: &RevisionId| {
        state.deployments().finish(&shop, id, BuildEnd::Ready, Vec::new(), None, None).await.unwrap();
    };
    for (after, still_building) in [(MOST_PASSED_OVER + 2, None), (3, Some(1))] {
        let mut made = Vec::new();
        for n in 0..=after {
            let (_, one) = authed(&app, Method::POST, deploys, None).await;
            made.push(RevisionId::parse(one["id"].as_str().unwrap()).unwrap());
            if Some(n) != still_building {
                ready(&made[n]).await;
            }
        }
        let promote = format!("{deploys}/{}/promote", made[0]);
        assert_eq!(authed(&app, Method::POST, &promote, None).await.0, StatusCode::OK);
        assert_eq!(going().await, Vec::<serde_json::Value>::new(), "a person passed over every one of them");
        let next = &made[1];
        if still_building.is_some() {
            let kept =
                state.deployments.set_status(&shop, next, RevisionStatus::Ready, None, vec![], None, None);
            kept.await.unwrap();
            assert_eq!(going().await, [json!(next.as_str())], "it was not ready to be passed over");
        }
        ready(next).await;
        let serves = if still_building.is_some() { next } else { &made[0] };
        assert_eq!(state.deployments.alias(&shop).await.unwrap().current(), Some(serves));
        assert_eq!(going().await, Vec::<serde_json::Value>::new());
    }
}

#[tokio::test]
async fn says_why_a_build_waits_when_no_server_can_take_it() {
    let (app, _) = project_with_builds(&[]).await;
    authed(&app, Method::POST, "/v1/projects/shop/deployments", None).await;
    let (_, list) = authed(&app, Method::GET, "/v1/projects/shop/deployments", None).await;
    let why = list[0]["waits"].as_str().unwrap_or_default();
    assert!(why.starts_with("no server yet: connect one"), "{list}");
    let (_, projects) = authed(&app, Method::GET, "/v1/projects", None).await;
    assert_eq!(projects[0]["newest"]["waits"], list[0]["waits"]);
}

#[tokio::test]
async fn promotes_and_rolls_back_without_rebuilding() {
    let (app, ids) = project_with_builds(&[("main", true), ("main", true)]).await;
    let (status, live) = authed(&app, Method::POST, "/v1/projects/shop/rollback", None).await;
    assert_eq!((status, live["id"].as_str()), (StatusCode::OK, Some(ids[0].as_str())));
    let promote = format!("/v1/projects/shop/deployments/{}/promote", ids[1]);
    let (status, live) = authed(&app, Method::POST, &promote, None).await;
    assert_eq!(
        (status, live["id"].as_str(), live["production"].as_bool()),
        (StatusCode::OK, Some(ids[1].as_str()), Some(true))
    );
}

#[tokio::test]
async fn explains_what_cannot_be_promoted_or_rolled_back() {
    let (app, ids) = project_with_builds(&[("main", false)]).await;
    let promote = format!("/v1/projects/shop/deployments/{}/promote", ids[0]);
    let (status, body) = authed(&app, Method::POST, &promote, None).await;
    assert_eq!((status, body["code"].as_str()), (StatusCode::CONFLICT, Some("conflict")));
    let (status, _) = authed(&app, Method::POST, "/v1/projects/shop/deployments/rev_404/promote", None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, body) = authed(&app, Method::POST, "/v1/projects/shop/rollback", None).await;
    assert_eq!(
        (status, body["message"].as_str()),
        (StatusCode::CONFLICT, Some("there is no earlier revision to roll back to"))
    );
}

/// Refused whatever it was made as, and before a preview's build is asked for (decision 0258).
#[tokio::test]
async fn refuses_to_promote_one_whose_preview_was_removed() {
    let state = state();
    let app = router(state.clone());
    authed(&app, Method::POST, "/v1/projects", Some(json!({"name": "shop", "repo": "acme/shop"}))).await;
    let shop = state.projects().get(&TeamId::first(), "shop").await.unwrap().id;
    let deploys = "/v1/projects/shop/deployments";
    let (_, made) = authed(&app, Method::POST, deploys, Some(json!({"branch": "feature/x"}))).await;
    let id = RevisionId::parse(made["id"].as_str().unwrap()).unwrap();
    state.deployments().finish(&shop, &id, BuildEnd::Ready, Vec::new(), None, None).await.unwrap();
    let removed = Removed { at: Timestamp::from_millis(1), by: "ana".to_owned() };
    let marked = state.deployments.remove_branch(&shop, "feature/x", None, removed).await.unwrap();
    assert_eq!(marked, std::slice::from_ref(&id));
    let (status, body) = authed(&app, Method::POST, &format!("{deploys}/{id}/promote"), None).await;
    assert_eq!((status, body["code"].as_str()), (StatusCode::CONFLICT, Some("conflict")));
    let message = body["message"].as_str().unwrap();
    assert!(message.contains("its preview was removed"), "{message}");
    assert!(message.contains("deploy the branch again"), "{message}");
}
