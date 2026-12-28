//! What a deploy says that is too large for the servers Weft makes, wherever `waits` is shown, and who is asked for it.

use std::sync::Arc;

use weft_adapter_fakes::FakeCloud;
use weft_domain::{AgentReport, CloudKind, ServerId};
use weft_ports::{OfferedSize, ServerStore};

use super::*;

const TODAYS: &str = "shop needs 2048 MB, and srv_1, where it runs, has room for 1200 MB, and no other server takes it: \
                      lower its memory, or connect a server";
const DEPLOYS: &str = "/v1/projects/shop/deployments";

/// A deploy of `shop` waits, which needs 2048 MB and runs on a server of the team's own with less. Weft makes servers in
/// a Hetzner account, of a size the provider lists with `listed_mb`.
async fn with_an_account(listed_mb: u32) -> (Router, crate::http::tests::State, Arc<FakeCloud>) {
    let slug = CloudKind::Hetzner.size().to_owned();
    let size = OfferedSize { slug, vcpus: 2, memory_mb: listed_mb, disk_gb: 40, price: None };
    let cloud = Arc::new(FakeCloud::for_token("provider-token").describing(vec![size]));
    let state = state().with_cloud(CloudKind::Hetzner, Arc::clone(&cloud));
    let (app, state) = shop_wants_more_on(state).await;
    let connect =
        json!({"provider": "hetzner", "region": "fra1", "max_servers": "3", "token": "provider-token"});
    let (status, body) = authed(&app, Method::POST, "/v1/clouds", Some(connect)).await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    authed(&app, Method::POST, DEPLOYS, None).await;
    (app, state, cloud)
}

/// What the lists say of shop's deploy: its own, its timeline, the projects' and the project's.
async fn listed(app: &Router) -> [String; 4] {
    let shop = shops(app, TOKEN).await;
    let (_, projects) = authed(app, Method::GET, "/v1/projects", None).await;
    let (_, project) = authed(app, Method::GET, "/v1/projects/shop", None).await;
    let step = &shop["timeline"]["steps"][0]["sub_status"];
    [&shop["waits"], step, &projects[0]["newest"]["waits"], &project["newest"]["waits"]]
        .map(|said| said.as_str().unwrap_or_default().to_owned())
}

async fn dry_run(app: &Router) -> String {
    let (status, plan) = authed(app, Method::POST, DEPLOYS, Some(json!({"dry_run": true}))).await;
    assert_eq!(status, StatusCode::OK, "{plan}");
    plan["waits"].as_str().unwrap().to_owned()
}

fn too_large_for(have: &str) -> String {
    format!(
        "shop needs 2048 MB, and the servers Weft makes in this account have {have} MB: lower its memory, or pick a \
         larger size"
    )
}

#[tokio::test]
async fn a_deploy_too_large_for_the_servers_weft_makes_says_so_and_only_a_dry_run_asks_the_provider() {
    let (app, state, cloud) = with_an_account(2048).await;
    let before = cloud.asked_for_sizes();
    assert_eq!(listed(&app).await, [TODAYS; 4], "no server of the size has said what it has");
    assert_eq!(cloud.asked_for_sizes(), before, "a list asked the provider");
    assert_eq!(dry_run(&app).await, too_large_for("about 1792"));
    assert_eq!(cloud.asked_for_sizes(), before + 1);

    let (status, made) = authed(&app, Method::POST, "/v1/clouds/hetzner/servers", None).await;
    assert_eq!(status, StatusCode::CREATED, "{made}");
    let made = ServerId::parse(made["id"].as_str().unwrap()).unwrap();
    let report = AgentReport::new("0.5.0", Some(1900));
    state.servers.seen(&made, &TeamId::first(), &report, state.clock.now()).await.unwrap();
    let before = cloud.asked_for_sizes();
    assert_eq!(listed(&app).await, [(); 4].map(|()| too_large_for("1900")));
    assert_eq!(dry_run(&app).await, too_large_for("1900"));
    assert_eq!(cloud.asked_for_sizes(), before, "a server of the size has said it");
}

#[tokio::test]
async fn a_deploy_that_a_new_server_could_hold_keeps_its_words() {
    let (app, _, _) = with_an_account(4096).await;
    assert_eq!(
        (dry_run(&app).await, listed(&app).await),
        (TODAYS.to_owned(), [TODAYS; 4].map(str::to_owned))
    );
}

#[tokio::test]
async fn a_deploy_keeps_its_words_while_the_account_is_not_scaled() {
    let (app, _, cloud) = with_an_account(2048).await;
    let before = cloud.asked_for_sizes();
    for (mode, says) in [("off", TODAYS.to_owned()), ("dry-run", too_large_for("about 1792"))] {
        let scaling = Some(json!({"mode": mode}));
        let (status, body) = authed(&app, Method::PUT, "/v1/clouds/hetzner/scaling", scaling).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(dry_run(&app).await, says, "{mode}");
    }
    assert_eq!(cloud.asked_for_sizes(), before + 1, "nobody asks for an account that is off");
}

#[tokio::test]
async fn a_dry_run_whose_provider_does_not_answer_keeps_its_words() {
    let (app, _, cloud) = with_an_account(2048).await;
    cloud.renew_token("another-token");
    assert_eq!(dry_run(&app).await, TODAYS);
}
