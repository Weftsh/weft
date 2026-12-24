//! Steps for metrics (decision 0054): requests through the router on the server, then what `weft metrics` reads.

use cucumber::{given, then, when};

use super::builds::through_the_router;
use super::projects::weft;
use super::replicas::take_a_turn;
use crate::world::{TOKEN, Weft};

/// Asks the router for `url` `times` times, each expected to be answered `status`, then has it write its report
/// for the agent at once, as it does every second.
async fn ask_the_router(world: &mut Weft, url: &str, times: u32, status: u16) {
    for _ in 0..times {
        let (answered, body) = through_the_router(world, url).await;
        assert_eq!(answered, status, "{url}: {body}");
    }
    let state = world.router_state.clone().expect("no server is connected");
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
    state.report_load(u64::try_from(now.as_millis()).unwrap_or(u64::MAX)).unwrap();
}

#[when(regex = r#"^the router on that server is asked for "([^"]+)" (\d+) times$"#)]
async fn asked_times(world: &mut Weft, url: String, times: u32) {
    ask_the_router(world, &url, times, 200).await;
}

#[when(regex = r#"^the router on that server is asked for "([^"]+)", which the app answers (\d+)$"#)]
async fn asked_once_for(world: &mut Weft, url: String, status: u16) {
    ask_the_router(world, &url, 1, status).await;
}

#[given(
    regex = r#"^the router on that server was asked for "([^"]+)" (\d+) times and the server took its next turn$"#
)]
async fn was_asked_times(world: &mut Weft, url: String, times: u32) {
    ask_the_router(world, &url, times, 200).await;
    take_a_turn(world).await;
}

#[then("`weft metrics shop --json` says how long the answers took and how much memory the app held")]
async fn the_json_says_latency_and_memory(world: &mut Weft) {
    let outcome = weft(world, "weft metrics shop --json", TOKEN).await;
    assert_eq!(outcome.code, 0, "{outcome:?}");
    let view: weft_contracts::MetricsView = serde_json::from_str(&outcome.stdout).unwrap();
    let [minute] = view.minutes.as_slice() else { panic!("one minute: {}", outcome.stdout) };
    let totals = minute.totals;
    assert!(totals.p50_us > 0 && totals.p95_us >= totals.p50_us, "{}", outcome.stdout);
    assert!(totals.bytes_out > 0, "{}", outcome.stdout);
    assert!(totals.memory_mb.is_some_and(|mb| mb > 0), "{}", outcome.stdout);
}

#[when(regex = r"^the newest deployment's app uses (\d+) MB of memory$")]
#[given(regex = r"^the newest deployment's app uses (\d+) MB of memory$")]
async fn the_newest_deployments_app_uses(world: &mut Weft, used_mb: u64) {
    let state = world.control_plane.as_ref().expect("the control plane is not running");
    let project = state.projects().get(&weft_domain::TeamId::first(), "shop").await.unwrap();
    let newest = state.deployments().list(&project.id).await.unwrap().revisions.remove(0);
    world.memory.uses(newest.id.as_str(), used_mb);
}

#[then(expr = "the newest deployment's metrics show {string}")]
async fn the_newest_deployments_metrics_show(world: &mut Weft, text: String) {
    let state = world.control_plane.as_ref().expect("the control plane is not running");
    let project = state.projects().get(&weft_domain::TeamId::first(), "shop").await.unwrap();
    let newest = state.deployments().list(&project.id).await.unwrap().revisions.remove(0);
    let outcome = weft(world, &format!("weft metrics shop --deployment {}", newest.id), TOKEN).await;
    assert_eq!(outcome.code, 0, "{outcome:?}");
    assert!(outcome.stdout.contains(&text), "{text:?} is not in:\n{}", outcome.stdout);
}
