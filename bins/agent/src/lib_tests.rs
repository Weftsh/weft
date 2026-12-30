use std::sync::Arc;
use std::time::Duration;

use serde_json::json;
use weft_adapter_fakes::{FixtureSource, ManualClock, MemoryRuntime, ScriptedRunner};
use weft_domain::{AppLimits, ConfigKind, DeploySpec, EnvTarget};
use weft_ports::{ProcessStatus, Runtime};
use weft_testkit::TempDir;

use super::*;

/// What a production is held to that sets nothing.
pub(crate) const LIVE: AppLimits = AppLimits::for_environment(EnvTarget::Production);

/// An agent whose control plane cannot be reached, on a server that has one routed revision with a worker.
pub(crate) fn stranded<R: Runtime + Send + Sync + 'static>(data: &TempDir, runtime: Arc<R>) -> Agent {
    calling(data, runtime, "http://127.0.0.1:1")
}

/// The same agent, calling the control plane at `control_plane`.
pub(crate) fn calling<R: Runtime + Send + Sync + 'static>(
    data: &TempDir,
    runtime: Arc<R>,
    control_plane: &str,
) -> Agent {
    let routes = json!({"routes": [
        {"host": "shop.weft.test", "project": "prj_1", "revision": "rev_1", "environment": "production"}
    ]});
    std::fs::write(data.path().join("routes.json"), routes.to_string()).unwrap();
    let builds = data.path().join("builds/prj_1");
    std::fs::create_dir_all(builds.join("rev_1")).unwrap();
    let mut spec = DeploySpec::empty(ConfigKind::Procfile);
    spec.services.push(weft_domain::Service {
        name: "worker".to_owned(),
        command: "node jobs.js".to_owned(),
        kind: weft_domain::ServiceKind::Worker,
    });
    std::fs::write(builds.join("rev_1.deploy.json"), serde_json::to_vec(&spec).unwrap()).unwrap();
    started_on(data, runtime, control_plane)
}

/// An agent started on what `data` holds already, as the one before it left it.
pub(crate) fn started_on<R: Runtime + Send + Sync + 'static>(
    data: &TempDir,
    runtime: Arc<R>,
    control_plane: &str,
) -> Agent {
    let config = Config {
        control_plane: control_plane.to_owned(),
        token: "t".to_owned(),
        server: weft_domain::ServerId::parse("srv_1").unwrap(),
        data_dir: data.path().to_path_buf(),
        poll: Duration::from_millis(10),
        build_timeout: Duration::from_secs(5),
        start_timeout: Duration::from_secs(5),
        git_base: "unused".to_owned(),
        router: "http://127.0.0.1:1".to_owned(),
        memory_mb: None,
        cpus: None,
        runtime: config::RuntimeChoice::Processes,
        gvisor_platform: None,
        public_address: None,
        screenshot_image: None,
        ruby_image: None,
        node_dist: None,
        npm_registry: String::new(),
        github_releases: String::new(),
        github_api: String::new(),
        cert_file: None,
        runtime_socket: None,
        disk_floor: weft_domain::DiskFloor::DEFAULT,
    };
    Agent::new(
        config,
        Box::new(FixtureSource::new("acme/shop", &[])),
        Box::new(ScriptedRunner::default()),
        Box::new(runtime),
    )
    .unwrap()
    .with_disk(|_| None)
}

#[test]
fn keeps_the_apps_running_while_the_control_plane_is_out_of_reach() {
    let data = TempDir::new("agent-stranded");
    let runtime = Arc::new(MemoryRuntime::default());
    let agent = stranded(&data, Arc::clone(&runtime));
    assert!(agent.run_once().is_err(), "the control plane is out of reach");
    assert_eq!(runtime.processes().unwrap(), [("prj_1.rev_1.worker".to_owned(), ProcessStatus::Running)]);
    // It crashes; the next turn, still without the control plane, starts it again.
    runtime.exit("prj_1.rev_1.worker", Some(1), "boom");
    assert!(agent.run_once().is_err());
    assert_eq!(runtime.processes().unwrap(), [("prj_1.rev_1.worker".to_owned(), ProcessStatus::Running)]);
}

fn running(runtime: &MemoryRuntime) -> bool {
    runtime.processes().unwrap() == [("prj_1.rev_1.worker".to_owned(), ProcessStatus::Running)]
}

#[test]
fn restarts_a_crashing_process_at_once_then_backs_off() {
    let data = TempDir::new("agent-backoff");
    let runtime = Arc::new(MemoryRuntime::default());
    let clock = Arc::new(ManualClock::at(1_000_000));
    let agent = stranded(&data, Arc::clone(&runtime)).with_clock(Arc::clone(&clock));
    let _ = agent.run_once();
    assert!(running(&runtime));
    // First crash: back at once.
    runtime.exit("prj_1.rev_1.worker", Some(1), "boom");
    let _ = agent.run_once();
    assert!(running(&runtime));
    // Second crash soon after: it waits ten seconds.
    runtime.exit("prj_1.rev_1.worker", Some(1), "boom");
    let _ = agent.run_once();
    assert!(!running(&runtime), "restarted without waiting");
    clock.advance(Duration::from_secs(10));
    let _ = agent.run_once();
    assert!(running(&runtime));
    // Third: twenty seconds, from when the agent sees it.
    runtime.exit("prj_1.rev_1.worker", Some(1), "boom");
    let _ = agent.run_once();
    clock.advance(Duration::from_secs(19));
    let _ = agent.run_once();
    assert!(!running(&runtime));
    clock.advance(Duration::from_secs(1));
    let _ = agent.run_once();
    assert!(running(&runtime));
    // After a minute up, a crash is forgiven: back at once.
    clock.advance(Duration::from_secs(61));
    runtime.exit("prj_1.rev_1.worker", Some(1), "boom");
    let _ = agent.run_once();
    assert!(running(&runtime));
}

fn command(
    agent: &Agent,
    boot: &std::sync::RwLock<Option<String>>,
    line: &str,
) -> weft_contracts::AgentAnswer {
    socket::carry_out(&agent.apps, boot, serde_json::from_str(line).unwrap())
}

fn stopped(runtime: &MemoryRuntime) -> bool {
    runtime.processes().unwrap().iter().all(|(_, status)| *status != ProcessStatus::Running)
}

#[test]
fn a_frozen_app_stays_stopped_until_it_is_woken_even_after_a_restart() {
    use weft_contracts::AgentAnswer;
    let data = TempDir::new("agent-frozen");
    let runtime = Arc::new(MemoryRuntime::default());
    let agent = stranded(&data, Arc::clone(&runtime));
    let _ = agent.run_once();
    let boot = std::sync::RwLock::new(None);
    assert!(matches!(
        command(&agent, &boot, r#"{"command":"hello","boot":"b1"}"#),
        AgentAnswer::Hello { .. }
    ));
    let freeze = r#"{"command":"freeze","boot":"b1","app":"prj_1/rev_1"}"#;
    assert_eq!(command(&agent, &boot, freeze), AgentAnswer::Done);
    assert!(stopped(&runtime));
    let _ = agent.run_once();
    assert!(stopped(&runtime), "the reconcile loop started a frozen app");
    // The next agent on this server reads what the last one froze.
    drop(agent);
    let runtime = Arc::new(MemoryRuntime::default());
    let agent = stranded(&data, Arc::clone(&runtime));
    let _ = agent.run_once();
    assert!(stopped(&runtime), "a restarted agent started a frozen app");
    let boot = std::sync::RwLock::new(None);
    let hello = command(&agent, &boot, r#"{"command":"hello","boot":"b2"}"#);
    assert_eq!(hello, AgentAnswer::Hello { frozen: vec!["prj_1/rev_1".to_owned()] });
    let wake = r#"{"command":"wake","boot":"b2","app":"prj_1/rev_1"}"#;
    assert_eq!(command(&agent, &boot, wake), AgentAnswer::Done);
    assert!(running(&runtime));
    let _ = agent.run_once();
    assert!(running(&runtime), "the reconcile loop stopped a woken app");
}

#[test]
fn ignores_a_command_from_a_router_that_has_restarted_since() {
    use weft_contracts::AgentAnswer;
    let data = TempDir::new("agent-fenced");
    let runtime = Arc::new(MemoryRuntime::default());
    let agent = stranded(&data, Arc::clone(&runtime));
    let _ = agent.run_once();
    let boot = std::sync::RwLock::new(None);
    let freeze = r#"{"command":"freeze","boot":"b1","app":"prj_1/rev_1"}"#;
    assert_eq!(
        command(&agent, &boot, freeze),
        AgentAnswer::Unheard,
        "nothing before a hello, and it says so"
    );
    command(&agent, &boot, r#"{"command":"hello","boot":"b1"}"#);
    command(&agent, &boot, r#"{"command":"hello","boot":"b2"}"#);
    assert_eq!(command(&agent, &boot, freeze), AgentAnswer::Stale);
    assert!(running(&runtime), "a gone router's freeze stopped the app");
}

#[test]
fn answers_the_router_on_its_socket() {
    use std::io::{BufRead, Write};
    let data = TempDir::new("agent-socket");
    let runtime = Arc::new(MemoryRuntime::default());
    let agent = stranded(&data, Arc::clone(&runtime));
    agent.listen().unwrap();
    let mut stream = std::os::unix::net::UnixStream::connect(data.path().join("agent.sock")).unwrap();
    stream.write_all(b"{\"command\":\"hello\",\"boot\":\"b1\"}\n").unwrap();
    let mut answer = String::new();
    std::io::BufReader::new(&stream).read_line(&mut answer).unwrap();
    assert_eq!(answer, "{\"answer\":\"hello\",\"frozen\":[]}\n");
}

#[test]
fn says_in_the_projects_logs_why_an_app_could_not_be_woken() {
    let data = TempDir::new("agent-wake-failed");
    let runtime = Arc::new(MemoryRuntime::default());
    let agent = stranded(&data, Arc::clone(&runtime));
    let boot = std::sync::RwLock::new(None);
    command(&agent, &boot, r#"{"command":"hello","boot":"b1"}"#);
    let wake = r#"{"command":"wake","boot":"b1","app":"prj_1/rev_9"}"#;
    assert!(matches!(command(&agent, &boot, wake), weft_contracts::AgentAnswer::Failed { .. }));
    let lines = agent.apps.collect_logs(0).lines;
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert_eq!((lines[0].project.as_str(), lines[0].revision.as_str()), ("prj_1", "rev_9"));
    assert!(lines[0].text.contains("could not wake this app: prj_1/rev_9 was not built on this server"));
}

#[test]
fn redacts_variables_values_from_the_agents_own_notes() {
    let data = TempDir::new("agent-notes-redacted");
    let agent = stranded(&data, Arc::new(MemoryRuntime::default()));
    std::fs::create_dir_all(data.path().join("builds/prj_1")).unwrap();
    let env = std::collections::BTreeMap::from([(
        "DATABASE_URL".to_owned(),
        "postgres://admin:hunter2@db".to_owned(),
    )]);
    agent.apps.save_env("prj_1", "rev_9", &env).unwrap();
    let said = "GET /api/sync answered 500: postgres://admin:hunter2@db refused";
    let note = weft_contracts::AgentLogLine {
        project: "prj_1".to_owned(),
        revision: "rev_9".to_owned(),
        process: "cron".to_owned(),
        at: 0,
        text: said.to_owned(),
    };
    agent.apps.notes().lock().unwrap().push(note);
    let lines = agent.apps.collect_logs(0).lines;
    assert_eq!(lines[0].text, "GET /api/sync answered 500: [redacted] refused");
}

#[test]
fn a_dropped_agent_lets_go_of_its_apps_while_its_socket_still_listens() {
    let data = TempDir::new("agent-dropped");
    let runtime = Arc::new(MemoryRuntime::default());
    let agent = stranded(&data, Arc::clone(&runtime));
    agent.listen().unwrap();
    drop(agent);
    // The runtime stops what it runs when it is dropped: held by the listener, every app would outlive us.
    assert_eq!(Arc::strong_count(&runtime), 1, "the socket's listener still holds the apps");
}

#[test]
fn a_preview_promoted_to_production_is_held_to_productions_limits_without_a_restart() {
    let data = TempDir::new("agent-limits");
    let runtime = Arc::new(MemoryRuntime::default());
    let agent = stranded(&data, Arc::clone(&runtime));
    let routes = |environments: &[&str]| {
        let routes: Vec<_> = environments
            .iter()
            .map(|e| json!({"host": format!("{e}.weft.test"), "project": "prj_1", "revision": "rev_1", "environment": e}))
            .collect();
        std::fs::write(data.path().join("routes.json"), json!({ "routes": routes }).to_string()).unwrap();
    };
    let limits = || runtime.spec("prj_1.rev_1.worker").map(|spec| spec.limits);
    routes(&["preview"]);
    let _ = agent.run_once();
    assert_eq!(limits(), Some(AppLimits::for_environment(EnvTarget::Preview)));
    routes(&["preview", "production"]);
    let _ = agent.run_once();
    assert_eq!(limits(), Some(AppLimits::for_environment(EnvTarget::Production)));
    assert!(running(&runtime), "raised in place, not restarted");
    // Production moves elsewhere: it keeps the processor and the process count while it runs, and its memory while less
    // could stop it.
    routes(&["preview"]);
    runtime.set_used_mb("prj_1.rev_1.worker", 240);
    let _ = agent.run_once();
    assert_eq!(limits(), Some(LIVE));
    runtime.set_used_mb("prj_1.rev_1.worker", 100);
    let _ = agent.run_once();
    assert_eq!(limits(), Some(AppLimits { memory_mb: 256, ..LIVE }));
    assert!(running(&runtime), "lowered in place, not restarted");
}

#[path = "snapshot_tests.rs"]
mod snapshots;

#[test]
fn sends_the_routers_access_minutes_as_the_access_process_and_removes_each_once_taken() {
    let data = TempDir::new("agent-access");
    let agent = stranded(&data, Arc::new(MemoryRuntime::default()));
    let folder = data.path().join("access");
    std::fs::create_dir_all(&folder).unwrap();
    let line = |minute: u64, process: &str, text: &str| weft_contracts::AgentLogLine {
        project: "prj_1".to_owned(),
        revision: "rev_9".to_owned(),
        process: process.to_owned(),
        at: minute,
        text: text.to_owned(),
    };
    let first =
        vec![line(60_000, "access", "allowed octocat (GitHub) from 203.0.113.9 at a.test: 3 requests")];
    let second =
        vec![line(120_000, "web", "refused monalisa (GitHub) from 203.0.113.9 at a.test: 1 request")];
    std::fs::write(folder.join("60000.json"), serde_json::to_vec(&first).unwrap()).unwrap();
    std::fs::write(folder.join("120000.json"), serde_json::to_vec(&second).unwrap()).unwrap();
    std::fs::write(folder.join("180000.json"), "not a minute").unwrap();
    std::fs::write(folder.join(".240000.json.tmp"), "still being written").unwrap();

    let unsent = agent.apps.collect_logs(0);
    assert_eq!(unsent.lines.len(), 2);
    drop(unsent);
    assert_eq!(
        std::fs::read_dir(&folder).unwrap().count(),
        4,
        "nothing is removed until the control plane takes it"
    );
    let whole = data.path().join(weft_contracts::WHOLE_LOG_DIR).join("prj_1");
    assert!(!whole.exists(), "nor kept in the project's whole log");

    let mut collected = agent.apps.collect_logs(0);
    let said: Vec<(&str, &str)> =
        collected.lines.iter().map(|l| (l.process.as_str(), l.text.as_str())).collect();
    assert_eq!(
        said,
        [
            ("access", "allowed octocat (GitHub) from 203.0.113.9 at a.test: 3 requests"),
            ("access", "refused monalisa (GitHub) from 203.0.113.9 at a.test: 1 request"),
        ],
        "oldest minute first, and every line from the folder is the access log's, whatever it says"
    );
    let all = collected.lines.len();
    agent.apps.taken(&mut collected, all);
    let left: Vec<String> =
        std::fs::read_dir(&folder).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
    assert_eq!(left, [".240000.json.tmp"], "the minute still being written waits");
    // Taken, they are in the project's whole log on this server too (decision 0085).
    let kept: String = std::fs::read_dir(&whole)
        .unwrap()
        .map(|file| std::fs::read_to_string(file.unwrap().path()).unwrap())
        .collect();
    assert!(kept.contains("allowed octocat") && kept.contains("refused monalisa"), "{kept}");
}

#[path = "moves_agent_tests.rs"]
mod moves;

#[test]
fn calls_no_cron_and_keeps_its_watermark_while_the_control_plane_is_out_of_reach() {
    let data = TempDir::new("agent-crons-stranded");
    let agent = stranded(&data, Arc::new(MemoryRuntime::default()));
    let spec_path = data.path().join("builds/prj_1/rev_1.deploy.json");
    let mut spec: DeploySpec = serde_json::from_slice(&std::fs::read(&spec_path).unwrap()).unwrap();
    spec.crons.push(weft_domain::Cron {
        task: weft_domain::CronTask::Path("/api/tick".to_owned()),
        schedule: "* * * * *".to_owned(),
    });
    std::fs::write(&spec_path, serde_json::to_vec(&spec).unwrap()).unwrap();
    // Its last table places shop's production here, but production may have been started elsewhere since
    // (decision 0177): only a table fetched for this check says where it runs now.
    assert!(agent.run_crons().is_empty(), "a cron called from the last table may be called on two servers");
    assert!(
        !data.path().join("crons.json").exists(),
        "the watermark stays, so the minutes missed are covered once a table is fetched"
    );
}
