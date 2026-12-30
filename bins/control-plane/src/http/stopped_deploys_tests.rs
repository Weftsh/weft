//! While an app is stopped nothing builds by itself, and a build whose result could not run is refused before anything of
//! it is written (decision 1829, points 3 and 4).

use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use axum::http::{Method, Request, StatusCode};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use tower::ServiceExt;
use weft_adapter_fakes::{FakeStripe, PLAN_PRICE, TestMessageAuth};
use weft_domain::{BuildEnd, NeedsPlan, Project, RevisionId, Stop, TeamId, UploadId};
use weft_ports::{ActivityStore, DeploymentStore, JobQueue, MessageAuth, ProjectStore, UploadStore};

use super::super::marketplace_tests::keep_service;
use super::super::router;
use super::super::tests::{State, authed, state};

const SECRET: &str = "the webhook secret";
const DEPLOYS: &str = "/v1/projects/shop/deployments";
const TAKEDOWN: &str = "/v1/abuse/takedowns/shop";
const SKIPPED: &str = "it is stopped: `weft projects start shop` starts it";
const KEPT: &str = "Nothing was deployed again: shop is stopped. Start it, then deploy to take the change";
const REFUSED: &str = "shop is stopped: `weft projects start shop` first";

/// `shop`, stopped, with two deployments of production's, the second of them live, and a preview of `cart`.
struct Shop {
    state: State,
    app: Router,
    project: Project,
    first: String,
    preview: String,
}

/// How much of `shop` there is that a deploy would change: its deployments, its open jobs, what production serves.
type Written = (usize, usize, Option<RevisionId>);

impl Shop {
    async fn stopped() -> Self {
        let state = state().with_github_webhook(TestMessageAuth::new(SECRET));
        let app = router(state.clone());
        authed(&app, Method::POST, "/v1/projects", Some(json!({"name": "shop", "repo": "acme/shop"}))).await;
        let project = state.projects().get(&TeamId::first(), "shop").await.unwrap();
        let mut made = Vec::new();
        for branch in ["main", "main", "cart"] {
            let body = json!({"branch": branch, "commit": "c".repeat(40)});
            let (_, started) = authed(&app, Method::POST, DEPLOYS, Some(body)).await;
            let id = RevisionId::parse(started["id"].as_str().unwrap()).unwrap();
            let end = BuildEnd::Ready;
            state.deployments().finish(&project.id, &id, end, Vec::new(), None, None).await.unwrap();
            made.push(id.to_string());
        }
        crate::fixtures::stop(&state, &project).await;
        let [first, _, preview] = made.try_into().unwrap();
        Self { state, app, project, first, preview }
    }

    /// The same shop on a control plane that bills: its app is live and its team has no card, so it needs the plan.
    fn needing_the_plan(mut self) -> Self {
        self.state = self.state.with_stripe(Arc::new(FakeStripe::default()), "the secret", PLAN_PRICE);
        self.app = router(self.state.clone());
        self
    }

    /// A folder uploaded to deploy, all of it there.
    async fn uploaded(&self) -> String {
        let archive = b"a folder, packed";
        let digest = weft_adapter_crypto::sha256_hex(archive);
        let made = json!({"bytes": archive.len(), "sha256": digest});
        let (_, upload) = self.ask(Method::POST, "/v1/projects/shop/uploads", Some(made)).await;
        let id = UploadId::parse(upload["id"].as_str().unwrap()).unwrap();
        self.state.uploads().receive(&TeamId::first(), &id, archive.to_vec(), &digest).await.unwrap();
        id.to_string()
    }

    async fn ask(&self, method: Method, path: &str, body: Option<Value>) -> (StatusCode, Value) {
        authed(&self.app, method, path, body).await
    }

    async fn takedown(&self) {
        let (status, _) = self.ask(Method::POST, TAKEDOWN, Some(json!({"reason": "Phishing"}))).await;
        assert_eq!(status, StatusCode::OK);
    }

    async fn delivered(&self, event: &str, body: Value) -> Value {
        let body = body.to_string();
        let tag = TestMessageAuth::new(SECRET).sign(body.as_bytes());
        let tag: String = tag.iter().map(|b| format!("{b:02x}")).collect();
        let request = Request::post("/v1/webhooks/github")
            .header("x-github-event", event)
            .header("x-hub-signature-256", format!("sha256={tag}"));
        let response = self.app.clone().oneshot(request.body(Body::from(body)).unwrap()).await.unwrap();
        assert_eq!(response.status(), StatusCode::ACCEPTED);
        serde_json::from_slice(&response.into_body().collect().await.unwrap().to_bytes()).unwrap()
    }

    async fn pushed(&self, branch: &str) -> Value {
        let reference = format!("refs/heads/{branch}");
        let repository = json!({"full_name": "acme/shop"});
        self.delivered("push", json!({"ref": reference, "after": "d".repeat(40), "repository": repository}))
            .await
    }

    async fn written(&self) -> Written {
        let id = &self.project.id;
        let made = self.state.deployments.revisions(id).await.unwrap().len();
        let live = self.state.deployments.alias(id).await.unwrap().current().cloned();
        (made, self.state.jobs.open(id).await.unwrap(), live)
    }

    async fn stop(&self) -> Option<Stop> {
        self.state.projects.by_id(&self.project.id).await.unwrap().unwrap().stopped
    }

    /// That `body` is refused at `path` with `why`, and that nothing of it was written.
    async fn refuses(&self, path: &str, body: Option<Value>, why: (StatusCode, &str, &str)) {
        let before = self.written().await;
        let (status, said) = self.ask(Method::POST, path, body).await;
        let message = said["message"].as_str().unwrap();
        assert_eq!((status, said["code"].as_str()), (why.0, Some(why.1)), "{path}: {said}");
        assert!(message.starts_with(why.2), "{path}: {message}");
        assert_eq!(self.written().await, before, "{path}");
    }
}

#[tokio::test]
async fn a_push_builds_nothing_and_a_pull_request_gets_no_comment_and_both_say_what_starts_the_app() {
    let shop = Shop::stopped().await;
    let before = shop.written().await;
    let skipped = json!([{"project": "shop", "reason": SKIPPED}]);
    let team = TeamId::first();
    for other_reasons in [false, true] {
        if other_reasons {
            shop.state.projects().set_auto_deploy(&team, "shop", false).await.unwrap();
            shop.state.projects().set_branch_previews_enabled(&team, "shop", false).await.unwrap();
        }
        for branch in ["main", "cart"] {
            let answer = shop.pushed(branch).await;
            assert_eq!(answer, json!({"deployments": [], "skipped": skipped}));
            let entry = shop.state.activity.recent(&team, 1).await.unwrap().remove(0);
            assert_eq!(entry.what, format!("skipped a push to {branch} of shop"));
            assert_eq!(entry.why, SKIPPED);
            let repository = json!({"full_name": "acme/shop"});
            let head = json!({"head": {"ref": branch, "repo": repository}});
            let event = json!({"action": "opened", "pull_request": head, "repository": repository});
            let answer = shop.delivered("pull_request", event).await;
            assert_eq!(answer, json!({"commented": [], "skipped": skipped}));
        }
    }
    assert_eq!(shop.written().await, before);
}

/// Every operation that deploys a change to the variables again, a dry run of it first where it has one.
#[tokio::test]
async fn a_change_to_the_variables_is_kept_and_deploys_nothing() {
    let shop = Shop::stopped().await;
    keep_service(&shop.state, "shop-db").await;
    shop.ask(Method::POST, "/v1/projects", Some(json!({"name": "blog", "repo": "acme/blog"}))).await;
    shop.ask(Method::PUT, "/v1/projects/blog/env/FROM", Some(json!({"value": "1"}))).await;
    let before = shop.written().await;
    let (key, service) = ("/v1/projects/shop/env/KEY", "/v1/marketplace/services/shop-db");
    let link = format!("{service}/links/shop");
    let copy = json!({"from": "blog", "environment": "production"});
    for (method, path, body) in [
        (Method::PUT, key, json!({"value": "1"})),
        (Method::DELETE, key, Value::Null),
        (Method::POST, "/v1/projects/shop/env/copy-from", copy),
        (Method::PUT, &link, json!({})),
        (Method::DELETE, &link, Value::Null),
        (Method::PUT, &link, json!({})),
        (Method::DELETE, service, Value::Null),
    ] {
        // A deleted service may be one of several projects', so its answer names the one it says it of.
        let kept = if path == service { format!("shop: {KEPT}") } else { KEPT.to_owned() };
        for dry_run in [true, false] {
            let (mut path, mut body) = (path.to_owned(), body.clone());
            match body.as_object_mut() {
                Some(body) => drop(body.insert("dry_run".to_owned(), json!(dry_run))),
                // The service has no bucket for its backups.
                None if path == service => path = format!("{path}?without_backup=true&dry_run={dry_run}"),
                None => path = format!("{path}?dry_run={dry_run}"),
            }
            let body = Some(body).filter(|body| !body.is_null());
            let (status, answer) = shop.ask(method.clone(), &path, body).await;
            assert_eq!(
                (status, &answer["kept"]),
                (StatusCode::OK, &json!([kept])),
                "{method} {path}: {answer}"
            );
            assert_eq!(answer.get("redeploys"), None, "{method} {path}: {answer}");
        }
    }
    let (status, rotated) = shop.ask(Method::POST, "/v1/projects/shop/app-key/rotate", None).await;
    assert_eq!((status, &rotated["kept"]), (StatusCode::OK, &json!([KEPT])), "{rotated}");
    assert_eq!(shop.written().await, before);
    let (_, vars) = shop.ask(Method::GET, "/v1/projects/shop/env/values/production", None).await;
    assert_eq!(vars["values"], json!({"FROM": "1"}), "the change itself was made");
}

#[tokio::test]
async fn a_change_that_would_have_deployed_nothing_says_nothing_of_the_stop() {
    let shop = Shop::stopped().await;
    let blog = json!({"name": "blog", "repo": "acme/blog"});
    shop.ask(Method::POST, "/v1/projects", Some(blog)).await;
    let blog = shop.state.projects().get(&TeamId::first(), "blog").await.unwrap();
    crate::fixtures::stop(&shop.state, &blog).await;
    let (status, set) = shop.ask(Method::PUT, "/v1/projects/blog/env/KEY", Some(json!({"value": "1"}))).await;
    assert_eq!((status, set.get("kept")), (StatusCode::OK, None), "{set}");
}

#[tokio::test]
async fn refuses_every_build_but_productions_before_anything_is_written() {
    let shop = Shop::stopped().await;
    let stopped = (StatusCode::CONFLICT, "conflict", REFUSED);
    let upload = shop.uploaded().await;
    let folder = json!({"branch": "cart", "upload": upload});
    let promote = format!("{DEPLOYS}/{}/promote", shop.preview);
    // Also where what it goes by has to be read table by table.
    for unread in [false, true] {
        shop.state.custom_domains.fail(unread);
        shop.refuses(DEPLOYS, Some(json!({"branch": "cart"})), stopped).await;
        shop.refuses(DEPLOYS, Some(folder.clone()), stopped).await;
        shop.refuses(&promote, None, stopped).await;
    }
    shop.state.custom_domains.fail(false);
    assert_eq!(
        shop.state.uploads.list(&TeamId::first()).await.unwrap()[0].deployed,
        None,
        "it can be deployed yet"
    );

    let before = shop.written().await;
    for branch in ["cart", "main"] {
        let (status, plan) =
            shop.ask(Method::POST, DEPLOYS, Some(json!({"branch": branch, "dry_run": true}))).await;
        assert_eq!((status, &plan["branch"]), (StatusCode::OK, &json!(branch)), "{plan}");
    }
    assert_eq!(shop.written().await, before);
    for body in [json!({}), json!({"upload": upload})] {
        let (status, taken) = shop.ask(Method::POST, DEPLOYS, Some(body)).await;
        assert_eq!((status, &taken["branch"]), (StatusCode::ACCEPTED, &json!("main")), "{taken}");
    }
}

#[tokio::test]
async fn a_team_that_needs_the_plan_is_told_the_stop_first_wherever_a_build_would_not_start_the_app() {
    let shop = Shop::stopped().await.needing_the_plan();
    let blog = json!({"name": "blog", "repo": "acme/blog"});
    shop.ask(Method::POST, "/v1/projects", Some(blog)).await;
    let stopped = (StatusCode::CONFLICT, "conflict", REFUSED);
    let plan = NeedsPlan::FirstAppLive.to_string();
    let needs_plan = (StatusCode::PAYMENT_REQUIRED, "billing_required", plan.as_str());

    let folder = json!({"branch": "cart", "upload": shop.uploaded().await});
    shop.refuses(DEPLOYS, Some(json!({"branch": "cart"})), stopped).await;
    shop.refuses(DEPLOYS, Some(folder), stopped).await;
    assert_eq!(shop.state.uploads.list(&TeamId::first()).await.unwrap()[0].deployed, None);
    shop.refuses(&format!("{DEPLOYS}/{}/promote", shop.preview), None, stopped).await;
    let before = shop.written().await;
    for branch in ["main", "cart"] {
        let skipped = json!([{"project": "shop", "reason": SKIPPED}]);
        assert_eq!(shop.pushed(branch).await, json!({"deployments": [], "skipped": skipped}));
    }
    let (_, set) = shop.ask(Method::PUT, "/v1/projects/shop/env/KEY", Some(json!({"value": "1"}))).await;
    assert_eq!(set["kept"], json!([KEPT]), "{set}");
    assert_eq!(shop.written().await, before);

    // What starts the app, or only says what a deploy would do, is the plan's to refuse, and so is a running app's.
    for body in [json!({}), json!({"dry_run": true}), json!({"branch": "cart", "dry_run": true})] {
        shop.refuses(DEPLOYS, Some(body), needs_plan).await;
    }
    let cart = Some(json!({"branch": "cart"}));
    shop.refuses("/v1/projects/blog/deployments", cart.clone(), needs_plan).await;
    shop.takedown().await;
    let down = "shop was taken down by this control plane's operator: Phishing";
    shop.refuses(DEPLOYS, cart, (StatusCode::FORBIDDEN, "forbidden", down)).await;
}

#[tokio::test]
async fn production_moves_to_a_deployment_of_its_own_and_the_app_stays_stopped() {
    let shop = Shop::stopped().await;
    let (stop, (_, _, second)) = (shop.stop().await, shop.written().await);
    let second = second.unwrap().to_string();
    assert!(stop.is_some());
    let promote = format!("{DEPLOYS}/{second}/promote");
    for (path, to) in [("/v1/projects/shop/rollback", &shop.first), (promote.as_str(), &second)] {
        let (status, moved) = shop.ask(Method::POST, path, None).await;
        assert_eq!((status, &moved["id"]), (StatusCode::OK, &json!(to)), "{moved}");
        assert_eq!(shop.written().await.2.unwrap().as_str(), to);
        assert_eq!(shop.stop().await, stop);
    }
}

#[tokio::test]
async fn a_takedown_is_said_before_a_stop() {
    let shop = Shop::stopped().await;
    shop.takedown().await;
    let down = "shop was taken down by this control plane's operator: Phishing";
    let refused = (StatusCode::FORBIDDEN, "forbidden", down);
    shop.refuses(DEPLOYS, Some(json!({"branch": "cart"})), refused).await;
    shop.refuses(&format!("{DEPLOYS}/{}/promote", shop.preview), None, refused).await;
    let answer = shop.pushed("cart").await;
    assert_eq!(answer.get("skipped"), None, "{answer}");
    assert!(answer["held"][0]["waits"].as_str().unwrap().starts_with(down), "{answer}");
    let (_, set) = shop.ask(Method::PUT, "/v1/projects/shop/env/KEY", Some(json!({"value": "1"}))).await;
    let kept = set["kept"][0].as_str().unwrap();
    assert!(kept.starts_with(&format!("Nothing was deployed again: {down}")), "{set}");
}
