//! `uptime.feature` (decision 0055): the control plane's uptime loop run once, its checks sent by the real probe
//! to the server's router as from outside, with production's name, as an operator's `WEFT_UPTIME_VIA` sends them.

use std::sync::Arc;
use std::time::Duration;

use cucumber::{given, then, when};
use weft_adapter_fetch::HttpProbe;

use super::projects::weft;
use crate::world::{TOKEN, Weft};

async fn check_production(world: &Weft) {
    let state = world.control_plane.as_ref().expect("the control plane is not running");
    let router = world.router.as_ref().expect("no server is connected");
    let probe = Arc::new(HttpProbe::via(&format!("http://{router}")).unwrap());
    weft_control_plane::uptime::check_every_production(state, &probe).await;
}

#[given("Weft checked production")]
#[when("Weft checks production")]
async fn weft_checks_production(world: &mut Weft) {
    check_production(world).await;
}

#[when("a minute later Weft checks production")]
async fn a_minute_later(world: &mut Weft) {
    world.clock.as_ref().expect("the control plane is not running").advance(Duration::from_secs(60));
    check_production(world).await;
}

/// Kills every process the server runs for shop, as a crash would, leaving the agent to find out on its next
/// turn.
#[when("the app's process on that server dies")]
async fn the_apps_process_dies(world: &mut Weft) {
    let state = world.control_plane.as_ref().expect("the control plane is not running");
    let project = state.projects().get(&weft_domain::TeamId::first(), "shop").await.unwrap();
    kill_all_of(&project.id, world.agent_data.as_ref().expect("no server is connected").path());
}

/// Kills every process of `project`'s that the server with its data in `data` runs.
pub(super) fn kill_all_of(project: &weft_domain::ProjectId, data: &std::path::Path) {
    let mut killed = 0;
    for entry in std::fs::read_dir(data.join("run")).unwrap().flatten() {
        let name = entry.file_name().into_string().unwrap_or_default();
        if !(name.starts_with(&format!("{project}.")) && name.ends_with(".pid")) {
            continue;
        }
        let record = std::fs::read_to_string(entry.path()).unwrap();
        let group = record.lines().next().unwrap_or_default().trim().to_owned();
        let status = std::process::Command::new("kill").args(["-KILL", "--", &format!("-{group}")]).status();
        assert!(status.unwrap().success(), "could not kill {name}");
        killed += 1;
    }
    assert!(killed > 0, "the server runs no process for {project}");
}

#[then(regex = r#"^`weft activity` says (once|twice) "([^"]+)"$"#)]
async fn the_activity_says_once(world: &mut Weft, times: String, text: String) {
    let outcome = weft(world, "weft activity", TOKEN).await;
    assert_eq!(outcome.code, 0, "{outcome:?}");
    let count = if times == "once" { 1 } else { 2 };
    assert_eq!(outcome.stdout.matches(&text).count(), count, "{text:?} {times} in:\n{}", outcome.stdout);
}
