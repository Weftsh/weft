//! A frozen app's snapshot, as the agent takes and restores it (decision 0052; `specs/tla/Snapshots.tla`),
//! against a runtime that keeps snapshots in memory as a server keeps them on its disk.

use std::sync::{Arc, RwLock};

use weft_adapter_fakes::MemoryRuntime;
use weft_contracts::AgentAnswer;
use weft_domain::{AppLimits, EnvTarget};
use weft_ports::Runtime;
use weft_testkit::TempDir;

use super::{Agent, command, running, started_on, stopped, stranded};
use crate::kept_file::tests::unreadable;

const WORKER: &str = "prj_1.rev_1.worker";

fn freeze(agent: &Agent, boot: &RwLock<Option<String>>) -> AgentAnswer {
    command(agent, boot, r#"{"command":"freeze","boot":"b1","app":"prj_1/rev_1"}"#)
}

fn wake(agent: &Agent, boot: &RwLock<Option<String>>) -> AgentAnswer {
    command(agent, boot, r#"{"command":"wake","boot":"b1","app":"prj_1/rev_1"}"#)
}

/// An agent running the worker, the router said hello to.
fn running_agent(data: &TempDir, runtime: &Arc<MemoryRuntime>) -> (Agent, RwLock<Option<String>>) {
    let agent = stranded(data, Arc::clone(runtime));
    let _ = agent.run_once();
    assert!(running(runtime));
    let boot = RwLock::new(None);
    command(&agent, &boot, r#"{"command":"hello","boot":"b1"}"#);
    (agent, boot)
}

fn recorded(data: &TempDir) -> bool {
    data.path().join("snapshots").join(format!("{WORKER}.json")).exists()
}

fn logged(agent: &Agent) -> Vec<String> {
    agent.apps.collect_logs(0).lines.into_iter().map(|line| line.text).collect()
}

#[test]
fn a_frozen_app_wakes_from_its_snapshot_where_it_was() {
    let data = TempDir::new("agent-snapshot");
    let runtime = Arc::new(MemoryRuntime::default());
    let (agent, boot) = running_agent(&data, &runtime);
    assert_eq!(freeze(&agent, &boot), AgentAnswer::Done);
    assert!(stopped(&runtime));
    assert_eq!(runtime.images(), [data.path().join("snapshots").join(WORKER)]);
    assert!(recorded(&data), "the snapshot is not recorded whole");
    let _ = agent.run_once();
    assert!(stopped(&runtime), "the reconcile loop started a frozen app");
    assert!(recorded(&data), "the reconcile loop forgot a frozen app's snapshot");
    assert_eq!(wake(&agent, &boot), AgentAnswer::Done);
    assert!(running(&runtime));
    assert_eq!(runtime.restored(), [WORKER], "started afresh, not restored");
    assert!(!recorded(&data), "a restored snapshot could be restored again");
    assert!(logged(&agent).is_empty(), "{:?}", logged(&agent));
    // Frozen again, it is a new snapshot that is taken and restored.
    assert_eq!(freeze(&agent, &boot), AgentAnswer::Done);
    assert_eq!(wake(&agent, &boot), AgentAnswer::Done);
    assert_eq!(runtime.restored(), [WORKER, WORKER]);
}

/// The new lines sent this turn, which the control plane took.
fn taken(agent: &Agent) -> Vec<String> {
    let collected = agent.apps.collect_logs(0);
    let said = collected.lines.iter().map(|line| line.text.clone()).collect();
    agent.apps.sent(collected);
    said
}

/// It wakes with no snapshot while a turn's lines are on their way: how far those reached is no place in what it prints
/// from then on.
#[test]
fn an_app_started_again_while_its_lines_are_sent_loses_none_of_its_new_ones() {
    let data = TempDir::new("agent-lines-meanwhile");
    let runtime = Arc::new(MemoryRuntime::default());
    let (agent, _boot) = running_agent(&data, &runtime);
    runtime.print(WORKER, "it listens\n");
    assert_eq!(taken(&agent), ["it listens"]);
    let on_their_way = agent.apps.collect_logs(0);
    runtime.stop(WORKER).unwrap();
    let _ = agent.apps.keep_routed(true);
    assert!(running(&runtime), "it was not started again");
    runtime.print(WORKER, "it listens\nit serves\n");
    agent.apps.sent(on_their_way);
    assert_eq!(taken(&agent), ["it listens", "it serves"]);
}

/// Nor does one that had said nothing yet when they were collected, as one started again at once on another port.
#[test]
fn an_app_started_twice_while_lines_are_sent_loses_none_of_its_new_ones() {
    let data = TempDir::new("agent-lines-started-twice");
    let runtime = Arc::new(MemoryRuntime::default());
    let (agent, _boot) = running_agent(&data, &runtime);
    for begun in 0..2 {
        if begun == 1 {
            runtime.print(WORKER, "its port was taken\n");
        }
        let on_their_way = (begun == 1).then(|| agent.apps.collect_logs(0));
        runtime.stop(WORKER).unwrap();
        let _ = agent.apps.keep_routed(true);
        if let Some(collected) = on_their_way {
            runtime.print(WORKER, "it listens on another\n");
            agent.apps.sent(collected);
        }
    }
    assert_eq!(taken(&agent), ["it listens on another"]);
}

/// Its output goes on where it was, so what was sent of it is not sent again, nor said to be missing where a server
/// has let go of it since.
#[test]
fn a_woken_app_s_lines_go_on_where_they_were_sent_to_across_an_agent_s_restart_too() {
    let data = TempDir::new("agent-snapshot-lines");
    let runtime = Arc::new(MemoryRuntime::default());
    let (agent, boot) = running_agent(&data, &runtime);
    runtime.print(WORKER, "one\n");
    assert_eq!(taken(&agent), ["one"]);
    runtime.print(WORKER, "two\n");
    assert_eq!(freeze(&agent, &boot), AgentAnswer::Done);
    // Turns go by as it sleeps.
    assert_eq!((taken(&agent), taken(&agent)), (vec![], vec![]));
    assert_eq!(wake(&agent, &boot), AgentAnswer::Done);
    assert_eq!(taken(&agent), ["two"], "what it said before it was frozen is sent again, or lost");
    freeze(&agent, &boot);
    let _ = taken(&agent);
    drop(agent);

    let (agent, boot) = (stranded(&data, Arc::clone(&runtime)), RwLock::new(None));
    command(&agent, &boot, r#"{"command":"hello","boot":"b1"}"#);
    let _ = taken(&agent);
    assert_eq!(wake(&agent, &boot), AgentAnswer::Done);
    runtime.print(WORKER, "three\n");
    assert_eq!(taken(&agent), ["three"]);
}

/// An app stopped where its snapshot could not be taken begins its output afresh, however far the one before was sent.
#[test]
fn an_app_that_wakes_afresh_has_all_of_its_new_output_sent() {
    let data = TempDir::new("agent-snapshot-afresh");
    let runtime = Arc::new(MemoryRuntime::default());
    runtime.cannot_snapshot("CRIU is not installed");
    let (agent, boot) = running_agent(&data, &runtime);
    runtime.print(WORKER, "one\n");
    assert_eq!(taken(&agent), ["one"]);
    assert_eq!(freeze(&agent, &boot), AgentAnswer::Done);
    let _ = taken(&agent);
    assert_eq!(wake(&agent, &boot), AgentAnswer::Done);
    runtime.print(WORKER, "one again\ntwo\n");
    assert_eq!(taken(&agent), ["one again", "two"]);
}

#[test]
fn the_next_agent_on_the_server_wakes_an_app_from_the_snapshot_the_last_one_took() {
    let data = TempDir::new("agent-snapshot-restart");
    let runtime = Arc::new(MemoryRuntime::default());
    let (agent, boot) = running_agent(&data, &runtime);
    freeze(&agent, &boot);
    drop(agent);
    let agent = stranded(&data, Arc::clone(&runtime));
    let _ = agent.run_once();
    assert!(stopped(&runtime));
    let boot = RwLock::new(None);
    command(&agent, &boot, r#"{"command":"hello","boot":"b1"}"#);
    assert_eq!(wake(&agent, &boot), AgentAnswer::Done);
    assert_eq!(runtime.restored(), [WORKER]);
}

/// The next agent on the server, which the router said hello to before its first turn.
fn started_again(data: &TempDir, runtime: &Arc<MemoryRuntime>) -> (Agent, RwLock<Option<String>>) {
    let (agent, boot) = (started_on(data, Arc::clone(runtime), "http://127.0.0.1:1"), RwLock::new(None));
    command(&agent, &boot, r#"{"command":"hello","boot":"b1"}"#);
    (agent, boot)
}

fn limits(runtime: &MemoryRuntime) -> AppLimits {
    runtime.spec(WORKER).unwrap().limits
}

/// Until 24 December 2026 it was brought back into a preview's memory, where a larger snapshot cannot be restored.
#[test]
fn a_production_woken_before_the_next_agent_s_first_turn_gets_productions_limits() {
    let data = TempDir::new("agent-snapshot-first-turn");
    let runtime = Arc::new(MemoryRuntime::default());
    let (agent, boot) = running_agent(&data, &runtime);
    assert_eq!(freeze(&agent, &boot), AgentAnswer::Done);
    drop(agent);
    let (agent, boot) = started_again(&data, &runtime);
    assert_eq!(wake(&agent, &boot), AgentAnswer::Done);
    assert_eq!(runtime.restored(), [WORKER]);
    assert_eq!(limits(&runtime), AppLimits::for_environment(EnvTarget::Production));
}

/// Whether its snapshot is restored or it starts afresh.
#[test]
fn a_frozen_app_wakes_with_the_memory_its_route_says_by_then() {
    for restored in [true, false] {
        let data = TempDir::new("agent-snapshot-figure");
        let runtime = Arc::new(MemoryRuntime::default());
        let (agent, boot) = running_agent(&data, &runtime);
        assert_eq!(freeze(&agent, &boot), AgentAnswer::Done);
        let path = data.path().join("routes.json");
        let mut table: serde_json::Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        table["routes"][0]["memory_mb"] = 128.into();
        std::fs::write(&path, table.to_string()).unwrap();
        let _ = agent.run_once();
        assert!(stopped(&runtime), "a changed figure woke it");
        if !restored {
            runtime.refuse_restores("its port was taken meanwhile");
        }
        assert_eq!(wake(&agent, &boot), AgentAnswer::Done);
        assert_eq!(runtime.restored().len(), usize::from(restored));
        assert_eq!(limits(&runtime).memory_mb, 128);
    }
}

/// With no table to read, the agent starts all the same, and knows nothing of the app until its first turn.
#[test]
fn an_agent_with_no_table_it_can_read_starts_and_wakes_apps() {
    for table in [None, Some("{\"routes\": [")] {
        let data = TempDir::new("agent-snapshot-no-table");
        let runtime = Arc::new(MemoryRuntime::default());
        let (agent, boot) = running_agent(&data, &runtime);
        assert_eq!(freeze(&agent, &boot), AgentAnswer::Done);
        drop(agent);
        let path = data.path().join("routes.json");
        table.map_or_else(|| std::fs::remove_file(&path), |text| std::fs::write(&path, text)).unwrap();
        let (agent, boot) = started_again(&data, &runtime);
        assert_eq!(wake(&agent, &boot), AgentAnswer::Done);
        assert!(running(&runtime));
        assert_eq!(limits(&runtime), AppLimits::for_environment(EnvTarget::Preview));
    }
}

/// What the last table said is no word of what a process was started with: the agent before this one may have ended
/// between writing the table and raising it.
#[test]
fn a_production_left_with_a_previews_limits_is_raised_at_the_next_agent_s_first_turn() {
    let data = TempDir::new("agent-raised-first-turn");
    let runtime = Arc::new(MemoryRuntime::default());
    let (agent, _boot) = running_agent(&data, &runtime);
    runtime.limit(WORKER, AppLimits::for_environment(EnvTarget::Preview)).unwrap();
    drop(agent);
    let (agent, _boot) = started_again(&data, &runtime);
    let _ = agent.run_once();
    assert!(running(&runtime));
    assert_eq!(limits(&runtime), AppLimits::for_environment(EnvTarget::Production));
}

#[test]
fn wakes_an_app_afresh_when_its_snapshot_cannot_be_restored() {
    let data = TempDir::new("agent-snapshot-refused");
    let runtime = Arc::new(MemoryRuntime::default());
    let (agent, boot) = running_agent(&data, &runtime);
    freeze(&agent, &boot);
    runtime.refuse_restores("its port was taken meanwhile");
    assert_eq!(wake(&agent, &boot), AgentAnswer::Done);
    assert!(running(&runtime));
    assert!(runtime.restored().is_empty());
    assert!(!recorded(&data));
    let said = logged(&agent);
    assert_eq!(said.len(), 1, "{said:?}");
    assert!(said[0].starts_with("could not restore the snapshot of prj_1.rev_1.worker, so it starts afresh"));
    assert!(said[0].contains("its port was taken meanwhile"), "{said:?}");
}

/// Until 30 December 2026 it started afresh and nothing said why. One with no record has nothing to say.
#[test]
fn wakes_an_app_afresh_and_says_why_when_its_snapshot_cannot_be_read() {
    for there in [true, false] {
        let data = TempDir::new("agent-snapshot-unreadable");
        let runtime = Arc::new(MemoryRuntime::default());
        let (agent, boot) = running_agent(&data, &runtime);
        freeze(&agent, &boot);
        let record = data.path().join("snapshots").join(format!("{WORKER}.json"));
        if there {
            unreadable(&record);
        } else {
            std::fs::remove_file(&record).unwrap();
        }
        assert_eq!(wake(&agent, &boot), AgentAnswer::Done);
        assert!(running(&runtime));
        assert!(runtime.restored().is_empty());
        let left = std::fs::read_dir(data.path().join("snapshots")).unwrap().count();
        assert_eq!(left, 0, "a later wake could go back to it");
        let lines = agent.apps.collect_logs(0).lines;
        let said: Vec<_> = lines.iter().map(|line| (line.process.as_str(), line.text.as_str())).collect();
        if there {
            let [("wake", text)] = said[..] else { panic!("{said:?}") };
            let why =
                text.strip_prefix("could not read the snapshot of prj_1.rev_1.worker, so it starts afresh: ");
            assert!(why.is_some_and(|why| !why.is_empty()), "{text}");
        } else {
            assert!(said.is_empty(), "{said:?}");
        }
    }
}

#[test]
fn stops_an_app_whose_snapshot_could_not_be_taken_and_says_why() {
    let data = TempDir::new("agent-snapshot-failed");
    let runtime = Arc::new(MemoryRuntime::default());
    let (agent, boot) = running_agent(&data, &runtime);
    runtime.refuse_checkpoints("Can't get rlimit");
    assert_eq!(freeze(&agent, &boot), AgentAnswer::Done);
    assert!(stopped(&runtime), "a process CRIU could not save runs on");
    assert!(!recorded(&data));
    let said = logged(&agent);
    assert_eq!(said.len(), 1, "{said:?}");
    assert!(said[0].starts_with("could not take a snapshot of prj_1.rev_1.worker, so it will start afresh"));
    assert_eq!(wake(&agent, &boot), AgentAnswer::Done);
    assert!(running(&runtime));
    assert!(runtime.restored().is_empty());
}

#[test]
fn stops_a_frozen_app_where_the_runtime_cannot_snapshot() {
    let data = TempDir::new("agent-snapshot-unable");
    let runtime = Arc::new(MemoryRuntime::default());
    runtime.cannot_snapshot("CRIU is not installed");
    let (agent, boot) = running_agent(&data, &runtime);
    assert_eq!(freeze(&agent, &boot), AgentAnswer::Done);
    assert!(stopped(&runtime));
    assert!(runtime.images().is_empty());
    assert_eq!(wake(&agent, &boot), AgentAnswer::Done);
    assert!(running(&runtime));
    assert!(logged(&agent).is_empty(), "nothing went wrong: {:?}", logged(&agent));
}

#[test]
fn forgets_the_snapshot_of_an_app_nothing_routes_to_any_more() {
    let data = TempDir::new("agent-snapshot-unrouted");
    let runtime = Arc::new(MemoryRuntime::default());
    let (agent, boot) = running_agent(&data, &runtime);
    freeze(&agent, &boot);
    std::fs::write(data.path().join("routes.json"), r#"{"routes": []}"#).unwrap();
    let _ = agent.run_once();
    assert!(!recorded(&data));
    let left: Vec<_> =
        std::fs::read_dir(data.path().join("snapshots")).unwrap().flatten().map(|e| e.path()).collect();
    assert!(left.is_empty(), "left behind: {left:?}");
}
