//! Production pointed at a deployment its server has no build of (decision 0036): what the answer to the promote, the
//! list of deployments and the activity log say of what is served meanwhile.

use axum::Router;
use axum::http::{Method, StatusCode};
use serde_json::{Value, json};

use super::tests::{agent, authed, state};

/// shop, its production's first deployment built on srv_1, which takes only production, and a preview's on srv_2.
struct Shop {
    app: Router,
    first: String,
    preview: String,
}

impl Shop {
    async fn new() -> Self {
        let app = super::router(state());
        authed(&app, Method::POST, "/v1/projects", Some(json!({"name": "shop", "repo": "acme/shop"}))).await;
        for (server, label) in [("srv_1", "prod"), ("srv_2", "preview")] {
            agent(&app, "/v1/agent/claim", json!({"server": server, "memory_mb": 2048})).await;
            let path = format!("/v1/servers/{server}/labels");
            let (status, said) = authed(&app, Method::PUT, &path, Some(json!({"labels": label}))).await;
            assert_eq!(status, StatusCode::OK, "{said}");
        }
        let first = built(&app, "srv_1", json!({})).await;
        let preview = built(&app, "srv_2", json!({"branch": "feature"})).await;
        Self { app, first, preview }
    }

    /// The answer to pointing production at `id`.
    async fn promote(&self, id: &str) -> Value {
        let path = format!("/v1/projects/shop/deployments/{id}/promote");
        let (status, live) = authed(&self.app, Method::POST, &path, None).await;
        assert_eq!((status, live["id"].as_str()), (StatusCode::OK, Some(id)), "{live}");
        live
    }

    /// srv_1 says it serves `revision`, in place of what `stands_in_for` says.
    async fn says(&self, revision: &str, stands_in_for: Value) {
        let mut app = json!({"project": "prj_1", "revision": revision, "state": "running"});
        if !stands_in_for.is_null() {
            app["stands_in_for"] = stands_in_for;
        }
        let (status, kept) =
            agent(&self.app, "/v1/agent/apps", json!({"server": "srv_1", "apps": [app]})).await;
        assert_eq!((status, kept["kept"].as_u64()), (StatusCode::OK, Some(1)), "{kept}");
    }

    /// srv_1 asks for the preview's build, from `folder`, and its build of it fails.
    async fn fails_to_build(&self, folder: &str) {
        let missing = json!({"server": "srv_1", "folder": folder,
            "missing": [{"project": "prj_1", "revision": self.preview}]});
        let (_, claimed) = agent(&self.app, "/v1/agent/claim", missing).await;
        let job = claimed["job"]["id"].as_str().expect("srv_1 builds it again");
        let failed =
            json!({"server": "srv_1", "succeeded": false, "detail": "`npm ci` exited with 1:\nno network"});
        let (status, said) = agent(&self.app, &format!("/v1/agent/jobs/{job}/report"), failed).await;
        assert_eq!(status, StatusCode::OK, "{said}");
    }

    async fn moving_over(&self) -> Vec<(String, Value)> {
        let (_, list) = authed(&self.app, Method::GET, "/v1/projects/shop/deployments", None).await;
        let over = |d: &Value| Some((d["id"].as_str()?.to_owned(), d.get("moving_over")?.clone()));
        list.as_array().unwrap().iter().filter_map(over).collect()
    }

    /// The activity log's lines about a build that failed.
    async fn logged(&self) -> Vec<(String, String)> {
        let (_, log) = authed(&self.app, Method::GET, "/v1/activity", None).await;
        let entries = log.as_array().unwrap_or_else(|| panic!("{log}")).iter();
        let words =
            |e: &Value| (e["what"].as_str().unwrap().to_owned(), e["why"].as_str().unwrap().to_owned());
        entries
            .filter(|e| e["by"] == "weft")
            .map(words)
            .filter(|(what, _)| what.contains("could not"))
            .collect()
    }
}

/// A deploy of shop as `asked`, built by `server`.
async fn built(app: &Router, server: &str, asked: Value) -> String {
    let (_, started) = authed(app, Method::POST, "/v1/projects/shop/deployments", Some(asked)).await;
    let (_, claimed) = agent(app, "/v1/agent/claim", json!({"server": server})).await;
    let job = claimed["job"]["id"].as_str().unwrap_or_else(|| panic!("{server} takes it: {claimed}"));
    let done = json!({"server": server, "succeeded": true, "commit": "c".repeat(40)});
    agent(app, &format!("/v1/agent/jobs/{job}/report"), done).await;
    started["id"].as_str().unwrap().to_owned()
}

#[tokio::test]
async fn a_promote_of_a_preview_built_elsewhere_says_productions_server_builds_it_first() {
    let shop = Shop::new().await;
    assert_eq!(shop.promote(&shop.preview).await["moving_over"], json!({"server": "srv_1"}));
    assert_eq!(shop.moving_over().await, [], "the list waits for srv_1's own word");
    shop.says(&shop.first, json!({"revision": shop.preview})).await;
    let over = json!({"server": "srv_1", "serves": shop.first});
    assert_eq!(shop.moving_over().await, [(shop.preview.clone(), over)]);

    shop.says(&shop.preview, Value::Null).await;
    assert_eq!(shop.moving_over().await, []);
    assert_eq!(shop.promote(&shop.first).await.get("moving_over"), None, "built there as production's");
    assert_eq!(shop.promote(&shop.preview).await.get("moving_over"), None, "srv_1 said it runs it");
}

#[tokio::test]
async fn a_build_production_waits_for_that_fails_is_in_the_activity_log_once_with_what_is_served() {
    let shop = Shop::new().await;
    shop.promote(&shop.preview).await;
    shop.says(&shop.first, json!({"revision": shop.preview})).await;
    shop.fails_to_build("a").await;
    let what = format!("srv_1 could not build {} of shop, which its production points at", shop.preview);
    let why =
        format!("`npm ci` exited with 1: no network; it goes on serving {}, and tries again", shop.first);
    assert_eq!(shop.logged().await, [(what.clone(), why.clone())]);

    // srv_1 says it from then on; it builds it again and fails again, and the log has its line.
    shop.says(&shop.first, json!({"revision": shop.preview, "failed": "`npm ci` exited with 1: no network"}))
        .await;
    let over =
        json!({"server": "srv_1", "serves": shop.first, "failed": "`npm ci` exited with 1: no network"});
    assert_eq!(shop.moving_over().await, [(shop.preview.clone(), over)]);
    shop.fails_to_build("b").await;
    assert_eq!(shop.logged().await, [(what, why)]);
}

#[tokio::test]
async fn an_agent_that_never_says_what_stands_in_is_answered_as_before() {
    let shop = Shop::new().await;
    shop.promote(&shop.preview).await;
    shop.says(&shop.preview, Value::Null).await;
    shop.fails_to_build("a").await;
    assert_eq!((shop.moving_over().await, shop.logged().await), (Vec::new(), Vec::new()));
}
