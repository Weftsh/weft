use serde_json::{Value, json};

use super::*;
use crate::{AgentHello, AssignedJob, Work};

/// A route of `prj_1`'s `rev_1`, as the control plane writes it, with `more` said on it.
fn route(environment: &str, more: Value) -> Value {
    let mut route =
        json!({ "host": "a.weft.app", "project": "prj_1", "revision": "rev_1", "environment": environment });
    let Value::Object(more) = more else { panic!("fields of a route") };
    route.as_object_mut().unwrap().extend(more);
    route
}

fn table(routes: &[Value], private: &[Value]) -> RoutingTable {
    serde_json::from_value(json!({ "routes": routes, "private": private })).unwrap()
}

/// What `rev_1` of `prj_1` is held to by these routes.
fn held_to(routes: &[Value]) -> Option<u64> {
    table(routes, &[]).memory_of("prj_1", "rev_1").map(NonZeroU64::get)
}

fn job(more: Value) -> Value {
    let mut work = json!({
        "kind": "build", "project": "prj_1", "revision": "rev_1", "repo": "acme/shop", "branch": "main",
        "production": true,
    });
    let Value::Object(more) = more else { panic!("fields of a job") };
    work.as_object_mut().unwrap().extend(more);
    json!({ "id": "job_1", "work": work, "lease_seconds": 60 })
}

fn figure_of(job: &AssignedJob) -> Option<u64> {
    let Work::Build { memory_mb, .. } = &job.work else { panic!("a build, not {:?}", job.work) };
    memory_mb.map(NonZeroU64::get)
}

#[test]
fn a_revision_is_held_to_productions_figure_also_when_it_is_the_smaller() {
    let live = route("production", json!({ "memory_mb": 128 }));
    let preview = route("preview", json!({ "memory_mb": 1024 }));
    assert_eq!(held_to(&[live.clone(), preview.clone()]), Some(128));
    assert_eq!(held_to(&[preview, live]), Some(128), "in whichever order they stand");
}

#[test]
fn a_revision_no_production_route_has_a_figure_for_is_held_to_its_other_routes() {
    let preview = route("preview", json!({ "memory_mb": 192 }));
    assert_eq!(held_to(std::slice::from_ref(&preview)), Some(192));
    assert_eq!(held_to(&[route("production", json!({})), preview.clone()]), Some(192));
    let larger = route("preview", json!({ "memory_mb": 256 }));
    assert_eq!(held_to(&[larger.clone(), preview.clone()]), Some(256), "the larger, should they differ");
    assert_eq!(held_to(&[preview, larger]), Some(256));
}

#[test]
fn only_the_routes_that_name_the_revision_say_its_figure_and_private_projects_do_too() {
    let of = |project: &str, revision: &str, figure: u64| {
        route("production", json!({ "project": project, "revision": revision, "memory_mb": figure }))
    };
    let table =
        table(&[of("prj_1", "rev_2", 512), of("prj_2", "rev_1", 1024)], &[of("prj_3", "rev_3", 2048)]);
    let held = |project, revision| table.memory_of(project, revision).map(NonZeroU64::get);
    assert_eq!(held("prj_1", "rev_1"), None);
    assert_eq!(held("prj_1", "rev_2"), Some(512));
    assert_eq!(held("prj_2", "rev_1"), Some(1024));
    assert_eq!(held("prj_3", "rev_3"), Some(2048), "a private project's");
}

#[test]
fn a_route_this_server_only_passes_on_says_nothing_whatever_stands_on_it() {
    let moving = |part: Value| route("production", json!({ "memory_mb": 2048, "moving": part }));
    let passed_on = moving(json!({ "part": "forwarding", "id": "mov_1", "to": "203.0.113.7" }));
    assert_eq!(held_to(std::slice::from_ref(&passed_on)), None);
    assert_eq!(held_to(&[passed_on, route("preview", json!({ "memory_mb": 256 }))]), Some(256));
    for part in ["arriving", "leaving", "arrived"] {
        assert_eq!(held_to(&[moving(json!({ "part": part, "id": "mov_1" }))]), Some(2048), "{part}");
    }
}

#[test]
fn nothing_is_said_of_a_revision_no_route_has_a_figure_for() {
    assert_eq!(held_to(&[]), None);
    assert_eq!(held_to(&[route("production", json!({})), route("preview", json!({}))]), None);
}

#[test]
fn a_figure_of_0_counts_as_not_said_and_costs_nothing_beside_it() {
    let none = route("production", json!({ "memory_mb": 0 }));
    let preview = route("preview", json!({ "memory_mb": 256 }));
    let read = table(&[none, preview], &[]);
    assert_eq!(
        read,
        table(&[route("production", json!({})), route("preview", json!({ "memory_mb": 256 }))], &[])
    );
    assert_eq!(read.memory_of("prj_1", "rev_1").map(NonZeroU64::get), Some(256));

    let read: AssignedJob = serde_json::from_value(job(json!({ "memory_mb": 0 }))).unwrap();
    assert_eq!(read, serde_json::from_value(job(json!({}))).unwrap());
    assert_eq!(figure_of(&read), None);
}

/// The agent and the control plane move to a release at different times: what one from before the words says reads as
/// "not said", and is written again as it was.
#[test]
fn a_route_a_job_and_a_hello_without_the_words_read_as_not_said() {
    let before = json!({ "routes": [route("production", json!({}))] });
    let table: RoutingTable = serde_json::from_value(before.clone()).unwrap();
    assert_eq!(table.routes[0].memory_mb, None);
    assert_eq!(json!(table), before);

    let read: AssignedJob = serde_json::from_value(job(json!({}))).unwrap();
    assert_eq!(figure_of(&read), None);
    assert_eq!(json!(read), job(json!({})));

    let before = json!({ "server": "srv_a" });
    let hello: AgentHello = serde_json::from_value(before.clone()).unwrap();
    assert!(!hello.takes_memory);
    assert_eq!(json!(hello), before);
}

#[test]
fn a_figure_and_that_an_agent_takes_one_are_written_as_they_are_read() {
    let said = json!({ "routes": [route("production", json!({ "memory_mb": 128 }))] });
    assert_eq!(json!(serde_json::from_value::<RoutingTable>(said.clone()).unwrap()), said);
    let said = job(json!({ "memory_mb": 128 }));
    let read: AssignedJob = serde_json::from_value(said.clone()).unwrap();
    assert_eq!(figure_of(&read), Some(128));
    assert_eq!(json!(read), said);
    let said = json!({ "server": "srv_a", "takes_memory": true });
    assert_eq!(json!(serde_json::from_value::<AgentHello>(said.clone()).unwrap()), said);
}

/// What an agent of today does with the figure is what this one does with a field from after it.
#[test]
fn a_route_and_a_job_with_a_field_of_a_later_release_are_read_and_the_rest_unharmed() {
    let later = |figure: u64| json!({ "memory_mb": figure, "memory_mb_of_a_later_release": 128 });
    let known = |figure: u64| json!({ "memory_mb": figure });
    let beside = route("preview", json!({ "host": "b.weft.app" }));
    assert_eq!(
        table(&[route("production", later(512)), beside.clone()], &[route("production", later(256))]),
        table(&[route("production", known(512)), beside], &[route("production", known(256))]),
    );
    let read: AssignedJob = serde_json::from_value(job(later(512))).unwrap();
    assert_eq!(read, serde_json::from_value(job(known(512))).unwrap());
    assert_eq!(figure_of(&read), Some(512));
}

#[test]
fn a_revision_runs_as_production_when_any_route_of_it_says_so_and_nobody_knows_where_none_names_it() {
    let marked = || route("preview", json!({ "runs_as_production": true }));
    let (live, preview) = (|| route("production", json!({})), || route("preview", json!({})));
    let says =
        |routes: &[Value], private: &[Value]| table(routes, private).runs_as_production("prj_1", "rev_1");
    assert_eq!(says(&[marked()], &[]), Some(true), "at its branch's address alone");
    assert_eq!(says(&[], &[marked()]), Some(true), "a private project's");
    assert_eq!(says(&[preview()], &[]), Some(false));
    assert_eq!(says(&[preview(), live()], &[]), Some(true), "a promoted preview");
    assert_eq!(says(&[route("production", json!({ "revision": "rev_0" }))], &[]), None);

    let written = json!({ "routes": [marked(), preview()] });
    assert_eq!(json!(serde_json::from_value::<RoutingTable>(written.clone()).unwrap()), written);
}
