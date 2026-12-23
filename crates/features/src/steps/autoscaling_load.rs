//! `autoscaling.feature`'s load (decision 0093): servers played through the agent API that say their processors, the
//! apps placed on them, and the minutes their agents send of what each app did, as a server's router and agent would.

use std::time::Duration;

use cucumber::{given, when};
use weft_contracts::{AgentMinute, Batch, MetricBatch, Work};
use weft_domain::{MinuteTotals, ScalingPolicy, TeamId};
use weft_ports::{Clock as _, MINUTE_MS};

use super::clouds::created;
use super::placement::{agent_call, ask_for_work};
use super::projects::weft;
use crate::world::{TOKEN, Weft};

/// The CPU each request takes where a step says only how an app answered: little, so the server is not busy by it.
const CPU_PER_REQUEST_MS: u64 = 5;

/// The commit a played server says it built.
pub(super) const COMMIT: &str = "c0ffeec0ffeec0ffeec0ffeec0ffeec0ffeec0ff";

/// A scenario's clock starts with the epoch, and the control plane keeps no minute that has yet to come: the first
/// server whose load a scenario tells joins once there have been as many minutes as the autoscaler reads.
pub(super) fn enough_minutes_have_been(world: &Weft) {
    let clock = world.clock.as_ref().expect("the control plane is not running");
    let minutes = Duration::from_secs(60 * (u64::from(ScalingPolicy::default().trend_minutes) + 1));
    clock.advance(minutes.saturating_sub(Duration::from_millis(clock.now().as_millis())));
}

/// `server` calls in for the first time, saying its memory and its processors.
pub(super) async fn calls_in(world: &mut Weft, server: &str, memory_mb: u64, cpus: u32) {
    enough_minutes_have_been(world);
    world.other_servers.retain(|(id, _)| id != server);
    world.processors.retain(|(id, _)| id != server);
    world.other_servers.push((server.to_owned(), memory_mb));
    world.processors.push((server.to_owned(), cpus));
    assert_eq!(ask_for_work(world, server).await.job, None, "it calls in before there is anything for it");
}

#[given(expr = "another server, {word}, with {int} MB and {int} processors calls in")]
async fn another_server_calls_in(world: &mut Weft, server: String, memory_mb: u64, cpus: u32) {
    calls_in(world, &server, memory_mb, cpus).await;
}

#[given(expr = "the server Weft made calls in with {int} MB and {int} processors")]
#[when(expr = "the server Weft made calls in with {int} MB and {int} processors")]
async fn the_made_server_calls_in(world: &mut Weft, memory_mb: u64, cpus: u32) {
    let id = created(world);
    calls_in(world, &id, memory_mb, cpus).await;
}

#[given(regex = r"^(\w+) and (\w+) run on (srv_\w+)$")]
async fn both_run_on(world: &mut Weft, first: String, second: String, server: String) {
    for project in [first, second] {
        runs_on(world, &project, &server).await;
    }
}

/// `project`, made if it is not yet, is deployed and placed on `server`, which builds it and says it succeeded.
async fn runs_on(world: &mut Weft, project: &str, server: &str) {
    let state = world.control_plane.clone().expect("the control plane is not running");
    if state.projects().get(&TeamId::first(), project).await.is_err() {
        let made = weft(world, &format!("weft projects create {project} --repo acme/{project}"), TOKEN).await;
        assert_eq!(made.code, 0, "{made:?}");
    }
    deployed_on(world, &format!("weft deploy {project}"), project, server, Some(COMMIT)).await;
}

/// `command` deploys `project`, and `server` is given the build and says it succeeded: of `commit`, or of a folder.
pub(super) async fn deployed_on(
    world: &mut Weft,
    command: &str,
    project: &str,
    server: &str,
    commit: Option<&str>,
) {
    let deployed = weft(world, command, TOKEN).await;
    assert_eq!(deployed.code, 0, "{deployed:?}");
    let job = ask_for_work(world, server).await.job.expect("it is given the build");
    let Work::Build { repo, .. } = &job.work else { panic!("a build, not {:?}", job.work) };
    assert_eq!(repo, &format!("acme/{project}"));
    let done = serde_json::json!({ "server": server, "succeeded": true, "commit": commit });
    agent_call(world, "POST", format!("/v1/agent/jobs/{}/report", job.id), Some(done)).await;
}

/// The processors `server` said it has.
fn processors(world: &Weft, server: &str) -> u64 {
    let cpus = world.processors.iter().find(|(id, _)| id == server).map(|(_, cpus)| *cpus);
    u64::from(cpus.expect("the server did not say its processors"))
}

/// What `project`'s production did on `server` in each of the last whole minutes, oldest first: requests, how long 95
/// in 100 took in milliseconds, and the CPU it used in milliseconds. The server calls in, as its agent does when it
/// sends them (a real server of the scenario's calls in on its own), and every minute is kept.
async fn sent(world: &mut Weft, project: &str, server: &str, minutes: Vec<(u64, u64, u64)>) {
    let real = world.pool.as_ref().is_some_and(|pool| pool.servers.iter().any(|s| s.id == server));
    if !real {
        ask_for_work(world, server).await;
    }
    let state = world.control_plane.clone().expect("the control plane is not running");
    let id = state.projects().get(&TeamId::first(), project).await.unwrap().id;
    let deployed = state.deployments().list(&id).await.unwrap();
    let revision = deployed.revisions.first().expect("it was deployed").id.to_string();
    // The window the autoscaler reads now: its last minute is the last one every agent has sent whole.
    let policy = ScalingPolicy::default();
    let start = weft_application::pool_load::window_start(&policy, state.clock.now());
    let count = u64::try_from(minutes.len()).unwrap();
    let first = start + (u64::from(policy.trend_minutes) - count) * MINUTE_MS;
    let minutes: Vec<AgentMinute> = minutes
        .into_iter()
        .zip(0..)
        .map(|((requests, p95_ms, cpu_ms), i)| AgentMinute {
            project: id.as_str().into(),
            revision: revision.as_str().into(),
            minute: first + i * MINUTE_MS,
            totals: MinuteTotals {
                requests,
                ok: requests,
                p95_us: p95_ms * 1000,
                cpu_ms: Some(cpu_ms),
                ..MinuteTotals::default()
            },
        })
        .collect();
    let minutes = Batch::split(minutes).remove(0);
    let batch = serde_json::to_value(MetricBatch { server: server.into(), minutes }).unwrap();
    let kept: serde_json::Value =
        serde_json::from_str(&agent_call(world, "POST", "/v1/agent/metrics".to_owned(), Some(batch)).await)
            .unwrap();
    assert_eq!(kept["kept"], count, "every minute is kept");
}

#[given(regex = r"^(\w+) used (\d+)% of (srv_\w+)'s processors in each of the last (\d+) minutes$")]
#[when(regex = r"^(\w+) used (\d+)% of (srv_\w+)'s processors in each of the last (\d+) minutes$")]
async fn used(world: &mut Weft, project: String, percent: u64, server: String, minutes: usize) {
    let cpu_ms = percent * processors(world, &server) * MINUTE_MS / 100;
    sent(world, &project, &server, vec![(600, 20, cpu_ms); minutes]).await;
}

#[given(
    regex = r"^(\w+)'s requests on (srv_\w+) rose from (\d+) to (\d+) a minute over the last (\d+) minutes, each taking (\d+) ms of CPU$"
)]
async fn rose(
    world: &mut Weft,
    project: String,
    server: String,
    from: u64,
    to: u64,
    minutes: u64,
    each_ms: u64,
) {
    let asked = (0..minutes).map(|i| from + (to - from) * i / (minutes - 1).max(1));
    let rows = asked.map(|requests| (requests, 20, requests * each_ms)).collect();
    sent(world, &project, &server, rows).await;
}

#[given(
    regex = r"^(\w+) on (srv_\w+) answered 95 in 100 requests within (\d+) ms, asked (\d+) times a minute, for the last (\d+) minutes$"
)]
async fn answered(
    world: &mut Weft,
    project: String,
    server: String,
    p95_ms: u64,
    requests: u64,
    minutes: usize,
) {
    sent(world, &project, &server, vec![(requests, p95_ms, requests * CPU_PER_REQUEST_MS); minutes]).await;
}
