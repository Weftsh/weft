//! `project-deletion.feature`: a deleted project's apps stop on its server, frozen ones are forgotten, and what
//! deleting answered as JSON.

use std::sync::Arc;

use cucumber::{given, then, when};
use weft_domain::{EnvTarget, Placement, ProjectId, ServerId, Timestamp};
use weft_ports::ServerStore;

use super::projects::weft;
use crate::world::{TOKEN, Weft};

#[given("the deleted project's server takes another turn")]
#[when("the deleted project's server takes another turn")]
#[then("the deleted project's server takes another turn")]
async fn the_server_takes_its_next_turn(world: &mut Weft) {
    let agent = Arc::clone(world.agent.as_ref().expect("no server is connected"));
    tokio::task::spawn_blocking(move || agent.run_once()).await.unwrap().unwrap();
}

/// The processes the server still runs for the project with id `project`, by the records it keeps of them.
fn processes_of(world: &Weft, project: &str) -> Vec<String> {
    let run = world.agent_data.as_ref().expect("no server is connected").path().join("run");
    std::fs::read_dir(&run)
        .map(|entries| {
            entries
                .flatten()
                .filter_map(|entry| entry.file_name().into_string().ok())
                .filter(|name| name.starts_with(&format!("{project}.")) && name.ends_with(".pid"))
                .collect()
        })
        .unwrap_or_default()
}

#[then(regex = r"^the server runs no process of (prj_\d+)$")]
async fn no_process_of(world: &mut Weft, project: String) {
    let agent = Arc::clone(world.agent.as_ref().expect("no server is connected"));
    let since = std::time::Instant::now();
    // A stopped process drains before it goes (decision 0035): the agent takes turns, as time passing would.
    while !processes_of(world, &project).is_empty() && since.elapsed() < std::time::Duration::from_secs(10) {
        let turn = Arc::clone(&agent);
        let _ = tokio::task::spawn_blocking(move || turn.run_once()).await;
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
    assert!(processes_of(world, &project).is_empty(), "{:?}", processes_of(world, &project));
}

#[then(regex = r"^the server keeps nothing frozen of (prj_\d+)$")]
fn nothing_frozen_of(world: &mut Weft, project: String) {
    let path = world.agent_data.as_ref().expect("no server is connected").path().join("frozen.json");
    let frozen = std::fs::read_to_string(&path).unwrap_or_default();
    assert!(!frozen.contains(&format!("{project}/")), "{frozen}");
}

#[then(regex = r#"^it prints JSON saying "([^"]+)" was deleted, with the domain "([^"]+)"$"#)]
async fn json_says_deleted(world: &mut Weft, name: String, domain: String) {
    let domain = super::hosts::scoped_host(world, &domain).await;
    let last = world.last.as_ref().expect("no command ran");
    let json: serde_json::Value =
        serde_json::from_str(&last.stdout).unwrap_or_else(|e| panic!("{e}: {}", last.stdout));
    assert_eq!(json["name"], serde_json::json!(name));
    assert_eq!(json["domains"], serde_json::json!([domain]));
}

#[then(expr = "`weft servers list` no longer shows {string}")]
async fn servers_do_not_show(world: &mut Weft, app: String) {
    let outcome = weft(world, "weft servers list", TOKEN).await;
    assert!(!outcome.stdout.contains(&app), "{}", outcome.stdout);
}

/// A claim that read the project just before it was deleted, and writes its placement just after.
#[when(regex = r"^a request that read docs before it was deleted places (prj_\d+) on (srv_\d+)$")]
async fn a_late_request_places(world: &mut Weft, project: String, server: String) {
    let state = world.control_plane.as_ref().expect("the control plane is not running");
    let late = Placement {
        project: ProjectId::parse(&project).unwrap(),
        environment: EnvTarget::Production,
        server: ServerId::parse(&server).unwrap(),
        memory_mb: 128,
        placed_at: Timestamp::from_millis(1),
    };
    state.servers.place(late).await.unwrap();
}
