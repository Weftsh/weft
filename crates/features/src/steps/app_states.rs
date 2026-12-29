//! `app-states.feature`: what each server says of the apps it serves, as the router beside its agent sees them, and
//! what every surface shows of it (decision 0097).

use std::sync::Arc;
use std::time::Duration;

use cucumber::{then, when};
use weft_contracts::{AppsReport, OverMemoryView, ReportedApp};
use weft_ports::Clock;

use super::networks::revision;
use super::placement::agent_call;
use crate::world::Weft;

/// The router writes its load report every second and the agent sends on what it says each turn: here the router
/// writes one by the control plane's clock, and the agent, its clock brought to the same time, takes a turn.
#[when("the server next says what its apps are doing")]
async fn the_server_says(world: &mut Weft) {
    let now = world.clock.as_ref().expect("the control plane is not running").now();
    let router = world.router_state.clone().expect("no server is connected");
    router.report_load(now.as_millis()).unwrap();
    let ours = world.server_clock.as_ref().expect("no server is connected");
    ours.advance(Duration::from_millis(now.as_millis().saturating_sub(ours.now().as_millis())));
    let agent = Arc::clone(world.agent.as_ref().expect("no server is connected"));
    tokio::task::spawn_blocking(move || agent.run_once()).await.unwrap().unwrap();
}

/// The server takes a turn, as one online does, and says next of shop's production, of a branch's newest preview, or of
/// the newest build of the production branch, which a rollback leaves, that it went over its memory and was started again.
#[when(
    regex = r"^(srv_\d+) says that shop's (production|preview of \S+|newest build of \S+) went over (\d+) MB (\d+) minutes ago, (\d+) times in 24 hours$"
)]
async fn went_over(world: &mut Weft, server: String, side: String, limit_mb: u64, ago: u64, times: u64) {
    the_server_says(world).await;
    let now = world.clock.as_ref().expect("the control plane is not running").now();
    let (project, revision) = revision(world, "shop", &side.replace("newest build of ", "preview of ")).await;
    let last = now.minus(Duration::from_secs(ago * 60)).as_millis();
    let app = ReportedApp {
        project: project.as_str().into(),
        revision: revision.as_str().into(),
        state: "running".into(),
        last_visit: None,
        freeze_after_seconds: None,
        stands_in_for: None,
        over_memory: Some(OverMemoryView { last, limit_mb, times }),
    };
    let report = AppsReport {
        server: server.as_str().into(),
        apps: vec![app].into(),
        tls: weft_domain::ServerTls::default(),
        answers_sent_on_challenges: false,
        stopped: Vec::new().into(),
    };
    let report = serde_json::to_value(report).unwrap();
    agent_call(world, "POST", weft_contracts::APPS_ROUTE.1.to_owned(), Some(report)).await;
}

/// The deployment of `branch` in the last `weft deployments list --json`.
pub(super) fn deployment(world: &Weft, branch: &str) -> serde_json::Value {
    let outcome = world.last.as_ref().expect("nothing was run");
    let listed: Vec<serde_json::Value> = serde_json::from_str(&outcome.stdout).expect("not a JSON list");
    let found = listed.into_iter().find(|d| d["branch"] == branch);
    found.unwrap_or_else(|| panic!("no deployment of {branch}: {}", outcome.stdout))
}

#[then(regex = r#"^the deployment of (\S+) is "([^"]+)" on (\S+)$"#)]
fn the_deployment_is(world: &mut Weft, branch: String, state: String, server: String) {
    let app = &deployment(world, &branch)["app"];
    assert_eq!(
        (app["state"].as_str(), app["server"].as_str()),
        (Some(state.as_str()), Some(server.as_str())),
        "{app}"
    );
}

#[then(regex = r"^the deployment of (\S+) says nothing of its app$")]
fn says_nothing(world: &mut Weft, branch: String) {
    let listed = deployment(world, &branch);
    assert!(listed.get("app").is_none(), "{listed}");
}

#[then(regex = r"^the deployment of (\S+) went over (\d+) MB (\d+) minutes ago, (\d+) times in 24 hours$")]
fn says_it_went_over(world: &mut Weft, branch: String, limit_mb: u64, ago: u64, times: u64) {
    let now = world.clock.as_ref().expect("the control plane is not running").now();
    let last = now.minus(Duration::from_secs(ago * 60)).as_millis();
    let said = serde_json::json!({"last": last, "limit_mb": limit_mb, "times": times});
    assert_eq!(deployment(world, &branch)["app"]["over_memory"], said);
}

#[then(regex = r"^the deployment of (\S+) says nothing of going over its memory$")]
fn says_nothing_of_memory(world: &mut Weft, branch: String) {
    let app = &deployment(world, &branch)["app"];
    assert!(app.is_object() && app.get("over_memory").is_none(), "{app}");
}
