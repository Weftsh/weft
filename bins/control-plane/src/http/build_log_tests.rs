//! `deployments.logs`: a deployment's build output, for its own project's readers alone (decision 0053).

use axum::http::{Method, StatusCode};
use serde_json::{Value, json};

use super::tests::{agent, authed, project_with_builds};

/// Sends lines as an agent would, for `project` (its id), each `(revision, process, text)`.
async fn sent(app: &axum::Router, project: &str, lines: &[(&str, &str, &str)]) {
    let lines: Vec<Value> = lines
        .iter()
        .map(|(revision, process, text)| {
            json!({"project": project, "revision": revision, "process": process, "at": 1, "text": text})
        })
        .collect();
    let (status, kept) = agent(app, "/v1/agent/logs", json!({"server": "srv_1", "lines": lines})).await;
    assert_eq!(status, StatusCode::OK, "{kept}");
}

async fn project_id(app: &axum::Router, name: &str) -> String {
    let (_, project) = authed(app, Method::GET, &format!("/v1/projects/{name}"), None).await;
    project["id"].as_str().unwrap().to_owned()
}

fn texts(view: &Value) -> Vec<&str> {
    view["lines"].as_array().unwrap().iter().map(|line| line["text"].as_str().unwrap()).collect()
}

#[tokio::test]
async fn reads_what_a_deployments_build_printed_and_nothing_else() {
    let (app, ids) = project_with_builds(&[("main", true), ("main", true)]).await;
    let shop = project_id(&app, "shop").await;
    let (first, second) = (ids[0].as_str(), ids[1].as_str());
    sent(
        &app,
        &shop,
        &[(first, "build", "installing"), (first, "web", "listening"), (second, "build", "compiling")],
    )
    .await;
    sent(&app, &shop, &[(first, "build", "built")]).await;
    let path = format!("/v1/projects/shop/deployments/{first}/logs");
    let (status, view) = authed(&app, Method::GET, &path, None).await;
    assert_eq!(status, StatusCode::OK, "{view}");
    assert_eq!(texts(&view), ["installing", "built"]);
    assert_eq!(view["lines"][0]["process"], "build");
    assert_eq!(view["next"], view["lines"][1]["seq"]);
    let (_, newest) = authed(&app, Method::GET, &format!("{path}?lines=1"), None).await;
    assert_eq!(texts(&newest), ["built"]);
    let after = view["lines"][0]["seq"].as_u64().unwrap();
    let (_, rest) = authed(&app, Method::GET, &format!("{path}?after={after}"), None).await;
    assert_eq!(texts(&rest), ["built"]);
    let (_, none_yet) = authed(&app, Method::GET, &format!("{path}?after={}", view["next"]), None).await;
    assert_eq!((texts(&none_yet).len(), &none_yet["next"]), (0, &view["next"]));
}

#[tokio::test]
async fn reads_no_build_log_through_a_project_it_is_not_of() {
    let (app, ids) = project_with_builds(&[("main", true)]).await;
    authed(&app, Method::POST, "/v1/projects", Some(json!({"name": "blog", "repo": "acme/blog"}))).await;
    let (_, theirs) = authed(&app, Method::POST, "/v1/projects/blog/deployments", None).await;
    let theirs = theirs["id"].as_str().unwrap().to_owned();
    let (shop, blog) = (project_id(&app, "shop").await, project_id(&app, "blog").await);
    sent(&app, &blog, &[(theirs.as_str(), "build", "blog's secret build")]).await;
    // Lines sent under shop for blog's deployment are not shop's deployment either.
    sent(&app, &shop, &[(theirs.as_str(), "build", "misfiled")]).await;
    for id in [theirs.as_str(), "rev_404", "..", "rev_1%2F..%2Flogs"] {
        let (status, answer) =
            authed(&app, Method::GET, &format!("/v1/projects/shop/deployments/{id}/logs"), None).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{id}: {answer}");
        assert!(!answer.to_string().contains("secret") && !answer.to_string().contains("misfiled"));
    }
    let (status, _) =
        authed(&app, Method::GET, &format!("/v1/projects/shop/deployments/{}/logs", ids[0]), None).await;
    assert_eq!(status, StatusCode::OK);
}

/// An agent sends again what is refused, so one line no store takes would hold back every line of its server for good.
#[tokio::test]
async fn one_line_of_a_batch_never_refuses_the_lines_beside_it() {
    let (app, ids) = project_with_builds(&[("main", true)]).await;
    let (shop, id) = (project_id(&app, "shop").await, ids[0].as_str());
    let line = |project: &str, text: &str| json!({"project": project, "revision": id, "process": "build", "at": 1, "text": text});
    let long = "x".repeat(100_000);
    let lines =
        json!([line(&shop, "a\0b"), line("no such id", "lost"), line(&shop, &long), line(&shop, "built")]);
    let (status, kept) = agent(&app, "/v1/agent/logs", json!({"server": "srv_1", "lines": lines})).await;
    assert_eq!((status, &kept["kept"]), (StatusCode::OK, &json!(3)), "{kept}");
    let (_, view) =
        authed(&app, Method::GET, &format!("/v1/projects/shop/deployments/{id}/logs"), None).await;
    assert_eq!(texts(&view), ["ab", &long[..4_096], "built"]);
}
