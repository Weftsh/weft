//! One-off commands (decision 0083): a server waiting for work runs a command it is handed; a server that claims
//! one and goes quiet fails it, and nothing runs it again.

use cucumber::{given, then, when};
use weft_contracts::{AgentHello, Claimed, RunOutput, Work};

use super::projects::weft;
use crate::world::{TOKEN, Weft};

#[given("the server is waiting for work")]
fn the_server_is_waiting_for_work(world: &mut Weft) {
    super::held::run(world);
}

#[then(expr = "the run it printed succeeded with exit code {int} and printed {string}")]
fn the_run_it_printed(world: &mut Weft, code: i32, text: String) {
    let printed: RunOutput = serde_json::from_str(&world.last().stdout).unwrap();
    assert_eq!((printed.run.state.as_str(), printed.run.exit_code), ("succeeded", Some(code)), "{printed:?}");
    assert!(printed.lines.iter().any(|line| line.text == text), "{printed:?}");
}

#[when("the server claims the run and goes quiet")]
async fn claims_the_run_and_goes_quiet(world: &mut Weft) {
    let claimed = claim(world).await;
    assert!(matches!(claimed.job.as_ref().map(|job| &job.work), Some(Work::Run { .. })), "{claimed:?}");
}

#[then("the server is handed nothing more")]
async fn handed_nothing_more(world: &mut Weft) {
    assert_eq!(claim(world).await.job, None);
}

#[when(regex = r"^I run `weft runs get (\S+)` with the run's id$")]
async fn i_read_the_run(world: &mut Weft, project: String) {
    let started = world
        .history
        .iter()
        .rev()
        .find(|(command, _)| command.starts_with("weft run "))
        .map(|(_, outcome)| outcome.stdout.clone())
        .expect("no run was started");
    // `Started <id>: ...`
    let id = started.split_whitespace().nth(1).expect("no run id").trim_end_matches(':').to_owned();
    let command = format!("weft runs get {project} {id}");
    let outcome = weft(world, &command, TOKEN).await;
    world.history.push((command, outcome.clone()));
    world.last = Some(outcome);
}

/// The connected server asks for work as an agent that takes runs, and takes what it is handed.
async fn claim(world: &Weft) -> Claimed {
    let hello = AgentHello {
        server: "srv_1".into(),
        version: None,
        memory_mb: None,
        cpus: None,
        arch: None,
        address: None,
        folder: None,
        missing: Vec::new().into(),
        wait_seconds: None,
        routes: None,
        updates_itself: false,
        router_down: false,
        edge_ready: false,
        edge_address: None,
        went_back: None,
        apps_silent: None,
        moves: Vec::new().into(),
        runs: true,
        builds_ahead: false,
        takes_folders: false,
        takes_memory: false,
        runs_services: false,
        spreads: false,
        plain_processes: false,
        router_key: None,
        bucket_away: None,
        router_version: None,
        routes_unread: None,
    };
    let body = super::placement::agent_call(
        world,
        "POST",
        "/v1/agent/claim".to_owned(),
        Some(serde_json::to_value(hello).unwrap()),
    );
    serde_json::from_str(&body.await).unwrap()
}
