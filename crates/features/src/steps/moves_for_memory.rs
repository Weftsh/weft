//! `moves-for-memory.feature`: an app whose next deploy needs more memory than its server has, moving to one that has it
//! (decision 0257, choice 6), between the real servers of `pool.rs` and ones played through the agent API.

use std::time::Duration;

use cucumber::{given, then, when};
use weft_contracts::AgentHello;
use weft_domain::{MemoryFigure, TeamId};
use weft_ports::ProjectStore;

use super::autoscaling_load::COMMIT;
use super::placement::{agent_call, claim, hello_of};
use super::projects::weft;
use crate::world::{TOKEN, Weft};

/// Played, so that it stays as it is said to be: a real agent here always takes an app's memory, and stages at once.
#[given(
    regex = r"^(srv_\d+|the server Weft made) with (\d+) MB calls in, its agent (one that takes|from before) an app's memory$"
)]
#[when(
    regex = r"^(srv_\d+|the server Weft made) with (\d+) MB calls in, its agent (one that takes|from before) an app's memory$"
)]
async fn calls_in(world: &mut Weft, id: String, memory_mb: u64, agent: String) {
    let id = super::moves::named(world, &id);
    if !world.other_servers.iter().any(|(server, _)| *server == id) {
        world.other_servers.push((id.clone(), memory_mb));
    }
    let hello = AgentHello { takes_memory: agent == "one that takes", ..hello_of(world, &id) };
    assert_eq!(claim(world, hello).await.job, None, "it was given a deploy that is not to run there");
}

#[when(regex = r"^(srv_\d+|the server Weft made), whose agent takes an app's memory, asks for work$")]
async fn asks_with_figures(world: &mut Weft, id: String) {
    let id = super::moves::named(world, &id);
    let hello = AgentHello { takes_memory: true, ..hello_of(world, &id) };
    world.claimed = Some(claim(world, hello).await);
}

/// `project`, made if it is not yet, is deployed there with the memory its project says.
#[given(regex = r"^(srv_\d+|the server Weft made), whose agent takes an app's memory, runs (\w+)$")]
async fn runs_with_figures(world: &mut Weft, id: String, project: String) {
    super::autoscaling_evens::made(world, &project).await;
    let deployed = weft(world, &format!("weft deploy {project}"), TOKEN).await;
    assert_eq!(deployed.code, 0, "{deployed:?}");
    let id = super::moves::named(world, &id);
    let hello = AgentHello { takes_memory: true, ..hello_of(world, &id) };
    let job = claim(world, hello).await.job.expect("it is given the build");
    let done = serde_json::json!({ "server": id, "succeeded": true, "commit": COMMIT });
    agent_call(world, "POST", format!("/v1/agent/jobs/{}/report", job.id), Some(done)).await;
}

/// As shop's is.
#[given(regex = r"^api's production is set to (\d+) MB$")]
async fn apis_production_is_set_to(world: &mut Weft, memory_mb: String) {
    let state = world.control_plane.as_ref().expect("the control plane is not running");
    let api = state.projects().get(&TeamId::first(), "api").await.unwrap().id;
    let production = MemoryFigure::parse(&memory_mb).unwrap();
    let mut set = |settings: &mut weft_ports::Settings| {
        settings.memory.production = production;
        true
    };
    state.projects.change_settings(&api, &mut set).await.unwrap().expect("api is a project");
}

/// The first, played, says so from its next call on. The other is a real one, whose agent says what this machine has.
#[given(regex = r"^(srv_\d+) has another kind of processor than srv_\d+$")]
async fn has_another_kind_of_processor(world: &mut Weft, id: String) {
    let kind = if std::env::consts::ARCH == "aarch64" { "x86_64" } else { "aarch64" };
    world.processor_kinds.push((id, kind.to_owned()));
}

#[then(regex = r"^`weft servers list` shows (\d+/\d+ MB) set aside on (srv_\d+)$")]
async fn shows_set_aside(world: &mut Weft, memory: String, id: String) {
    let listed = weft(world, "weft servers list", TOKEN).await.stdout;
    let row = listed.lines().find(|line| line.starts_with(&format!("{id} "))).expect(&listed);
    assert!(row.contains(&format!("  {memory}")), "{listed}");
}

/// However far it is: srv_2 may still be starting the app, or serve it while the other forwards.
#[then(regex = r"^shop's move from (srv_\d+) to (srv_\d+) is not over$")]
async fn the_move_is_not_over(world: &mut Weft, from: String, to: String) {
    for id in [&from, &to] {
        let lines = super::moves::under(world, id).await;
        let moving = format!("moving shop from {from} to {to}: ");
        assert!(lines.iter().any(|line| line.starts_with(&moving)), "under {id}: {lines:?}");
    }
}

/// Long enough for what an agent looks at each minute, as whether the bucket has the builds that run there.
#[when(regex = r"^(\d+) minutes pass for Weft and its servers$")]
async fn minutes_pass(world: &mut Weft, minutes: u64) {
    super::pool::time_passes(world, Duration::from_secs(minutes * 60)).await;
}
