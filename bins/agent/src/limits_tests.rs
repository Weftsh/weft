use std::sync::Arc;

use serde_json::json;
use weft_adapter_fakes::MemoryRuntime;
use weft_contracts::{HostRoute, RouteEnvironment};
use weft_ports::Runtime as _;
use weft_testkit::TempDir;

use super::*;
use crate::Agent;
use crate::tests::{started_on, stranded};

fn route(revision: &str, environment: RouteEnvironment) -> HostRoute {
    HostRoute {
        host: format!("{revision}.example.test"),
        project: "prj_1".to_owned(),
        revision: revision.to_owned(),
        environment,
        freeze_after_seconds: None,
        moving: None,
        spread_from: None,
        memory_mb: None,
        runs_as_production: false,
        servers: Vec::new(),
        published: Vec::new(),
    }
}

fn table(routes: Vec<HostRoute>) -> RoutingTable {
    RoutingTable { routes, ..RoutingTable::default() }
}

fn keys(revisions: &[&str]) -> BTreeSet<String> {
    revisions.iter().map(|r| Upstreams::key("prj_1", r)).collect()
}

const PRODUCTION: AppLimits = AppLimits::for_environment(EnvTarget::Production);
const PREVIEW: AppLimits = AppLimits::for_environment(EnvTarget::Preview);

#[test]
fn an_app_nobody_has_said_anything_about_gets_previews_limits() {
    assert_eq!(Held::default().limits(&Upstreams::key("prj_1", "rev_1")), PREVIEW);
}

#[test]
fn a_fresh_build_has_what_its_job_said_until_a_table_names_it() {
    let (held, key) = (Held::default(), Upstreams::key("prj_1", "rev_1"));
    held.launched(key.clone(), PRODUCTION);
    assert_eq!(held.limits(&key), PRODUCTION);
    held.follow(&table(vec![]), &keys(&["rev_1"]));
    assert_eq!(held.limits(&key), PRODUCTION, "being built, and named by no route yet");
    held.follow(&table(vec![route("rev_1", RouteEnvironment::Preview)]), &keys(&["rev_1"]));
    assert_eq!(held.limits(&key), PREVIEW);
}

#[test]
fn a_preview_promoted_to_production_has_productions_limits() {
    let (held, key) = (Held::default(), Upstreams::key("prj_1", "rev_1"));
    held.follow(&table(vec![route("rev_1", RouteEnvironment::Preview)]), &keys(&["rev_1"]));
    assert_eq!(held.limits(&key), PREVIEW);
    let promoted =
        table(vec![route("rev_1", RouteEnvironment::Preview), route("rev_1", RouteEnvironment::Production)]);
    held.follow(&promoted, &keys(&["rev_1"]));
    assert_eq!(held.limits(&key), PRODUCTION);
}

#[test]
fn a_revision_that_stops_being_production_has_previews_limits() {
    let held = Held::default();
    held.follow(&table(vec![route("rev_1", RouteEnvironment::Production)]), &keys(&["rev_1"]));
    let rolled_back =
        table(vec![route("rev_1", RouteEnvironment::Preview), route("rev_0", RouteEnvironment::Production)]);
    held.follow(&rolled_back, &keys(&["rev_0", "rev_1"]));
    assert_eq!(held.limits(&Upstreams::key("prj_1", "rev_0")), PRODUCTION);
    assert_eq!(held.limits(&Upstreams::key("prj_1", "rev_1")), PREVIEW);
}

/// After a rollback, the newest build of production's branch answers at that branch's address alone.
#[test]
fn a_build_production_left_in_a_rollback_keeps_productions_limits() {
    let held = Held::default();
    let newest = HostRoute { runs_as_production: true, ..route("rev_1", RouteEnvironment::Preview) };
    let rolled_back = table(vec![newest, route("rev_0", RouteEnvironment::Production)]);
    held.follow(&rolled_back, &keys(&["rev_0", "rev_1"]));
    assert_eq!(held.limits(&Upstreams::key("prj_1", "rev_1")), PRODUCTION);
}

#[test]
fn an_app_no_longer_routed_is_forgotten() {
    let held = Held::default();
    held.follow(&table(vec![route("rev_1", RouteEnvironment::Production)]), &keys(&["rev_1"]));
    held.follow(&table(vec![]), &keys(&[]));
    assert_eq!(held.limits(&Upstreams::key("prj_1", "rev_1")), PREVIEW);
}

#[test]
fn the_table_read_at_the_start_says_the_limits_until_the_first_followed() {
    let key = Upstreams::key("prj_1", "rev_1");
    let held = Held::at_start(&table(vec![route("rev_1", RouteEnvironment::Production)]));
    assert_eq!(held.limits(&key), PRODUCTION);
    assert_eq!(held.limits(&Upstreams::key("prj_1", "rev_2")), PREVIEW);
    held.follow(&table(vec![]), &keys(&[]));
    assert_eq!(held.limits(&key), PREVIEW, "no longer routed, it is forgotten");
}

#[test]
fn a_revision_that_is_productions_and_a_previews_has_productions_figure_also_when_it_is_the_smaller() {
    let figure = |environment, memory_mb| HostRoute {
        memory_mb: std::num::NonZeroU64::new(memory_mb),
        ..route("rev_1", environment)
    };
    let both =
        table(vec![figure(RouteEnvironment::Preview, 1024), figure(RouteEnvironment::Production, 128)]);
    let limits = Held::at_start(&both).limits(&Upstreams::key("prj_1", "rev_1"));
    assert_eq!(limits, AppLimits { memory_mb: 128, ..PRODUCTION });
}

#[test]
fn a_running_process_gets_less_memory_only_below_nine_tenths_of_it_and_never_less_of_the_rest() {
    let next = |limits, used_mb, due| next(HeldTo { limits, used_mb }, due);
    assert_eq!(next(PREVIEW, 256, PRODUCTION), Some(PRODUCTION), "more, at once");
    assert_eq!(next(PRODUCTION, 231, PREVIEW), None);
    assert_eq!(next(PRODUCTION, 230, PREVIEW), Some(AppLimits { memory_mb: 256, ..PRODUCTION }));
    assert_eq!(next(PRODUCTION, 0, PRODUCTION), None, "it has it");
    let (small, large) =
        (AppLimits { memory_mb: 128, ..PRODUCTION }, AppLimits { memory_mb: 512, ..PREVIEW });
    assert_eq!(
        next(large, 200, small),
        Some(AppLimits { memory_mb: 512, ..PRODUCTION }),
        "the rest goes up alone"
    );
}

const WORKER: &str = "prj_1.rev_1.worker";

/// Has production's route say `memory_mb`, or nothing.
fn say(data: &TempDir, memory_mb: Option<u64>) {
    let mut route =
        json!({"host": "a.test", "project": "prj_1", "revision": "rev_1", "environment": "production"});
    if let Some(memory_mb) = memory_mb {
        route["memory_mb"] = memory_mb.into();
    }
    std::fs::write(data.path().join("routes.json"), json!({ "routes": [route] }).to_string()).unwrap();
}

/// An agent that runs production's worker at 512 MB, which has printed a line: a process started again has not.
fn at_512(data: &TempDir) -> (Agent, Arc<MemoryRuntime>) {
    let runtime = Arc::new(MemoryRuntime::default());
    let agent = stranded(data, Arc::clone(&runtime));
    assert_eq!(turn(&agent, &runtime), 512, "no route says a figure");
    runtime.print(WORKER, "the first");
    (agent, runtime)
}

/// The agent takes a turn that goes well: what the worker is held to after it, in MB.
fn turn(agent: &Agent, runtime: &MemoryRuntime) -> u64 {
    assert_eq!(agent.apps.keep_routed(false), Vec::<String>::new());
    runtime.held_to(WORKER).unwrap().limits.memory_mb
}

/// `Raise`, `Lower` and `StartAgain` of `specs/tla/AppMemory.tla`. An agent that lowers a process below what it uses is
/// `AppMemoryMC.must-fail-squeeze.cfg`.
#[test]
fn raises_a_running_process_at_once_and_lowers_it_only_once_it_uses_less() {
    let data = TempDir::new("agent-memory");
    let (agent, runtime) = at_512(&data);
    say(&data, Some(2048));
    assert_eq!(turn(&agent, &runtime), 2048, "Raise");
    say(&data, None);
    assert_eq!(turn(&agent, &runtime), 512);

    say(&data, Some(128));
    runtime.set_used_mb(WORKER, 120);
    assert_eq!(turn(&agent, &runtime), 512, "squeezed");
    runtime.set_used_mb(WORKER, 100);
    assert_eq!(turn(&agent, &runtime), 128, "Lower");
    assert_eq!(runtime.output_tail(WORKER), "the first", "the same process all the while");

    say(&data, Some(512));
    assert_eq!(turn(&agent, &runtime), 512);
    say(&data, Some(128));
    runtime.set_used_mb(WORKER, 500);
    runtime.exit(WORKER, Some(1), "crashed");
    let _ = agent.run_once();
    assert_eq!(runtime.held_to(WORKER).unwrap().limits.memory_mb, 128, "StartAgain");
}

#[test]
fn the_next_agent_meets_a_figure_the_one_before_it_could_not() {
    let data = TempDir::new("agent-memory-next");
    let (agent, runtime) = at_512(&data);
    say(&data, Some(128));
    runtime.set_used_mb(WORKER, 120);
    assert_eq!(turn(&agent, &runtime), 512);
    drop(agent);
    let agent = started_on(&data, Arc::clone(&runtime), "http://127.0.0.1:1");
    assert_eq!(turn(&agent, &runtime), 512, "it still uses too much");
    runtime.set_used_mb(WORKER, 100);
    assert_eq!(turn(&agent, &runtime), 128);

    drop(agent);
    say(&data, Some(2048));
    let agent = started_on(&data, Arc::clone(&runtime), "http://127.0.0.1:1");
    assert_eq!(turn(&agent, &runtime), 2048);
    assert_eq!(runtime.output_tail(WORKER), "the first", "the same process all the while");
}

#[test]
fn changes_nothing_while_the_runtime_cannot_tell_and_meets_the_figure_once_it_can() {
    let data = TempDir::new("agent-memory-untold");
    let (agent, runtime) = at_512(&data);
    for figure in [128, 2048] {
        say(&data, Some(figure));
        runtime.cannot_tell_limits(true);
        // Asked for a change, it would say so.
        runtime.refuse_limits(Some("asked"));
        assert_eq!(agent.apps.keep_routed(false), Vec::<String>::new());
        runtime.cannot_tell_limits(false);
        runtime.refuse_limits(None);
        assert_eq!(turn(&agent, &runtime), figure);
    }
}

#[test]
fn asks_for_a_change_only_where_there_is_one_and_again_after_one_that_failed() {
    let data = TempDir::new("agent-memory-refused");
    let (agent, runtime) = at_512(&data);
    runtime.refuse_limits(Some("runc is gone"));
    assert_eq!(turn(&agent, &runtime), 512);
    say(&data, Some(1024));
    for _ in 0..2 {
        let said = agent.apps.keep_routed(false);
        assert_eq!(said, ["could not change the limits of `prj_1.rev_1.worker`: runc is gone"]);
    }
    runtime.refuse_limits(None);
    assert_eq!(turn(&agent, &runtime), 1024);
}
