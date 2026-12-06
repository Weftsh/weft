//! `app-states.feature`: what each server says of the apps it serves, as the router beside its agent sees them, and
//! what every surface shows of it (decision 0097).

use std::sync::Arc;
use std::time::Duration;

use cucumber::{then, when};
use weft_ports::Clock;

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

/// The deployment of `branch` in the last `weft deployments list --json`.
fn deployment(world: &Weft, branch: &str) -> serde_json::Value {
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
