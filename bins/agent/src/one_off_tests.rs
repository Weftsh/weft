//! A run (decision 0083) on a server with shop's build: in a copy of it, with its variables, its lines sent as its
//! own process.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use weft_adapter_fakes::{FixtureSource, MemoryRuntime};
use weft_contracts::{AssignedJob, Work};
use weft_domain::{ConfigKind, DeploySpec, ImageConfig};
use weft_testkit::TempDir;

use crate::Agent;
use crate::claimed::beside_a_job::stays;
use crate::config::{Config, RuntimeChoice};
use crate::kept_file::tests::{there_and_unreadable, unreadable};
use crate::work::Worked;

/// The limit of a run that is not about the limit: far past what it takes on a busy machine.
const ENOUGH: Duration = Duration::from_secs(60);

/// An agent with shop's revision built, running build commands with the shell.
fn built(data: &TempDir, spec: &DeploySpec) -> Agent {
    built_with_limit(data, spec, ENOUGH)
}

/// The same, each command it runs stopped after `limit`.
fn built_with_limit(data: &TempDir, spec: &DeploySpec, limit: Duration) -> Agent {
    let builds = data.path().join("builds/prj_1");
    std::fs::create_dir_all(builds.join("rev_1")).unwrap();
    std::fs::write(builds.join("rev_1/server.py"), "print('hello')\n").unwrap();
    std::fs::write(builds.join("rev_1.deploy.json"), serde_json::to_vec(spec).unwrap()).unwrap();
    let env = BTreeMap::from([
        ("DATABASE_URL".to_owned(), "postgres://db.internal/shop".to_owned()),
        ("STRIPE_KEY".to_owned(), "sk_live_abcdef123456".to_owned()),
    ]);
    std::fs::write(builds.join("rev_1.env.json"), serde_json::to_vec(&env).unwrap()).unwrap();
    let config = Config {
        control_plane: "http://127.0.0.1:1".to_owned(),
        token: "t".to_owned(),
        server: weft_domain::ServerId::parse("srv_1").unwrap(),
        data_dir: data.path().to_path_buf(),
        poll: Duration::from_millis(10),
        build_timeout: limit,
        start_timeout: Duration::from_secs(5),
        git_base: "unused".to_owned(),
        router: "http://127.0.0.1:1".to_owned(),
        memory_mb: None,
        cpus: None,
        runtime: RuntimeChoice::Processes,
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
        Box::new(weft_adapter_process::ShellRunner),
        Box::new(Arc::new(MemoryRuntime::default())),
    )
    .unwrap()
    .with_disk(|_| None)
}

fn job(command: &str) -> AssignedJob {
    let work =
        Work::Run { project: "prj_1".to_owned(), revision: "rev_1".to_owned(), command: command.to_owned() };
    AssignedJob { id: "job_7".to_owned(), work, lease_seconds: 30 }
}

/// How a run ended, its exit code, and each line it printed as it would be sent: its process and its text.
type Ran = (Result<(), String>, Option<i32>, Vec<(String, String)>);

/// Runs `command` as the agent works a job it was handed.
fn ran(agent: &Agent, command: &str) -> Ran {
    let mut worked = Worked::default();
    let outcome = agent.work(&job(command), &mut worked);
    let collected = agent.apps.build_logs.collect(&BTreeMap::new(), 0);
    let lines = collected.lines.into_iter().map(|line| (line.process, line.text)).collect();
    agent.apps.build_logs.forget(&collected.done);
    (outcome, worked.exit_code, lines)
}

fn procfile() -> DeploySpec {
    DeploySpec::empty(ConfigKind::Procfile)
}

#[test]
fn runs_a_command_in_a_copy_of_the_build_with_its_variables_and_sends_what_it_printed_as_the_run() {
    let data = TempDir::new("agent-run");
    let agent = built(&data, &procfile());
    let (outcome, code, lines) = ran(&agent, "printenv DATABASE_URL; ls; echo $PORT; pwd");
    assert_eq!((outcome, code), (Ok(()), Some(0)));
    let printed: Vec<&str> = lines.iter().map(|(_, text)| text.as_str()).collect();
    assert!(lines.iter().all(|(process, _)| process == "run:job_7"), "{lines:?}");
    assert!(printed.contains(&"[redacted]"), "its variables, redacted: {printed:?}");
    assert!(printed.contains(&"server.py"), "{printed:?}");
    assert!(printed.contains(&""), "no PORT: {printed:?}");
    let copy = data.path().join("runs/job_7");
    assert!(printed.iter().any(|line| *line == copy.display().to_string()), "in its copy: {printed:?}");
    assert!(!copy.exists(), "the copy is gone once it ends");
    assert!(!data.path().join("runs/job_7.log").exists(), "and its log once it is sent");
}

#[test]
fn keeps_the_exit_code_of_a_command_that_failed_and_never_changes_the_build() {
    let data = TempDir::new("agent-run-fails");
    let agent = built(&data, &procfile());
    let (outcome, code, lines) = ran(&agent, "rm server.py && echo removed && exit 3");
    assert_eq!((outcome, code), (Err("the command exited with code 3".to_owned()), Some(3)));
    assert!(lines.iter().any(|(_, text)| text == "removed"), "{lines:?}");
    assert!(data.path().join("builds/prj_1/rev_1/server.py").exists(), "the app's own build is as it was");
}

#[test]
fn redacts_its_variables_from_why_it_failed() {
    let data = TempDir::new("agent-run-redacts");
    let agent = built(&data, &procfile());
    let (outcome, _, lines) = ran(&agent, "echo the key is $STRIPE_KEY; exit 1");
    assert_eq!(outcome, Err("the command exited with code 1".to_owned()));
    assert!(lines.iter().any(|(_, text)| text == "the key is [redacted]"), "{lines:?}");
    assert!(lines.iter().all(|(_, text)| !text.contains("sk_live")), "{lines:?}");
}

#[test]
fn stops_a_command_at_its_time_limit_with_no_exit_code() {
    let data = TempDir::new("agent-run-timeout");
    let agent = built_with_limit(&data, &procfile(), Duration::from_secs(2));
    let (outcome, code, _) = ran(&agent, "sleep 30");
    assert_eq!(code, None);
    assert_eq!(outcome, Err("the command ran out of time after 2 seconds and was stopped".to_owned()));
}

#[test]
fn says_why_when_the_server_no_longer_has_the_build() {
    let data = TempDir::new("agent-run-gone");
    let agent = built(&data, &procfile());
    std::fs::remove_dir_all(data.path().join("builds/prj_1/rev_1")).unwrap();
    let (outcome, code, _) = ran(&agent, "ls");
    let gone = "this server no longer has the build of rev_1: run the command against a newer deployment";
    assert_eq!((outcome, code), (Err(gone.to_owned()), None));
}

/// A deploy spec for an app built from its Dockerfile, its image working in `/app`.
fn image() -> DeploySpec {
    let mut spec = procfile();
    spec.image = Some(ImageConfig {
        env: vec![
            ("NODE_ENV".to_owned(), "production".to_owned()),
            ("DATABASE_URL".to_owned(), "from-the-image".to_owned()),
        ],
        working_dir: Some("/app".to_owned()),
        ..ImageConfig::default()
    });
    spec
}

#[test]
fn runs_a_command_against_an_image_in_its_working_directory_with_its_variables_and_the_apps() {
    let data = TempDir::new("agent-run-image");
    let agent = built(&data, &image());
    let rootfs = data.path().join("builds/prj_1/rev_1").join(ImageConfig::ROOTFS);
    std::fs::create_dir_all(rootfs.join("app")).unwrap();
    std::fs::create_dir_all(rootfs.join("bin")).unwrap();
    // The process runner runs it on the server, not in the image: all a test without containers can hold.
    std::os::unix::fs::symlink("/bin/sh", rootfs.join("bin/sh")).unwrap();
    let (outcome, code, lines) = ran(&agent, "pwd; echo $NODE_ENV; printenv DATABASE_URL");
    assert_eq!((outcome, code), (Ok(()), Some(0)));
    let printed: Vec<&str> = lines.iter().map(|(_, text)| text.as_str()).skip(1).collect();
    let app = data.path().join("runs/job_7").join(ImageConfig::ROOTFS).join("app");
    assert_eq!(
        printed,
        [app.display().to_string().as_str(), "production", "[redacted]"],
        "the app's DATABASE_URL"
    );
}

#[test]
fn refuses_an_image_with_no_shell_to_run_the_command_with() {
    let data = TempDir::new("agent-run-no-shell");
    let agent = built(&data, &image());
    std::fs::create_dir_all(data.path().join("builds/prj_1/rev_1").join(ImageConfig::ROOTFS)).unwrap();
    let (outcome, code, _) = ran(&agent, "ls");
    assert_eq!(
        (outcome, code),
        (Err("the app's image has no /bin/sh to run the command with".to_owned()), None)
    );
}

#[test]
fn an_agent_that_starts_removes_the_copies_a_run_left_when_the_last_one_stopped_mid_run() {
    let data = TempDir::new("agent-run-left");
    let left = data.path().join("runs/cron-29943015-2");
    std::fs::create_dir_all(&left).unwrap();
    std::fs::write(left.join("server.py"), "print('hello')\n").unwrap();
    std::fs::write(data.path().join("runs/cron-29943015-2.log"), "$ sleep 100\n").unwrap();
    let agent = built(&data, &procfile());
    let runs: Vec<_> =
        std::fs::read_dir(data.path().join("runs")).unwrap().flatten().map(|e| e.file_name()).collect();
    assert!(runs.is_empty(), "nothing is left of a run no agent is sending: {runs:?}");
    let (outcome, _, _) = ran(&agent, "true");
    assert_eq!(outcome, Ok(()), "and runs go on as before");
}

#[test]
fn a_runs_copy_holds_nothing_from_where_a_link_the_app_swapped_in_leads() {
    let dir = TempDir::new("agent-run-swapped");
    let copy = dir.path().join("runs/run_1");
    crate::archive_pack::tests::never_reads_through_a_swapped_link(dir.path(), |build| {
        super::copy_build(build, &copy).unwrap();
        copy.clone()
    });
}

#[test]
fn an_agent_that_starts_removes_a_runs_copy_however_deep_the_app_made_it() {
    let data = TempDir::new("agent-run-deep");
    std::fs::create_dir(data.path().join("runs")).unwrap();
    weft_testkit::deep_tree(&data.path().join("runs/run_1"), 2_200);
    let folder = data.path().to_path_buf();
    let small = std::thread::Builder::new().stack_size(128 << 10);
    small.spawn(move || super::clear_runs(&folder)).unwrap().join().unwrap();
    assert_eq!(std::fs::read_dir(data.path().join("runs")).unwrap().count(), 0);
}

/// Whether this server says it no longer has the build, and ran nothing.
fn refused(said: &str) -> bool {
    said.contains("this server no longer has the build of rev_1")
}

/// Deletes shop's build while `begins` begins a command on it, which waits until all of it is gone.
fn deleted_as(agent: &Agent, begins: impl FnOnce() + Send) {
    let deletes = agent.deletion_turn();
    std::thread::scope(|scope| {
        scope.spawn(begins);
        assert!(stays(|| !agent.apps.build_logs.unsent("prj_1", "rev_1")), "it did not wait for its turn");
        crate::builds_here::remove_build(&agent.config.data_dir, "prj_1", "rev_1").unwrap();
        drop(deletes);
    });
}

/// "beside-a-command" in `specs/tla/PreviewRemovalServer.tla`: it would run in a copy of what is left, and succeed.
#[test]
fn a_command_begins_once_the_build_under_deletion_is_gone_and_is_refused() {
    let data = TempDir::new("agent-run-deleted");
    let agent = built(&data, &procfile());
    let mut worked = Worked::default();
    let mut outcome = Ok(());
    deleted_as(&agent, || outcome = agent.work(&job("touch ../../ran"), &mut worked));
    assert!(refused(&outcome.unwrap_err()));
    assert_eq!(worked.exit_code, None);
}

/// Shop's cron that runs `command`, its time come.
fn due(command: &str) -> weft_application::DueCron {
    weft_application::DueCron {
        project: "prj_1".to_owned(),
        revision: "rev_1".to_owned(),
        host: "shop.weft.localhost".to_owned(),
        task: weft_domain::CronTask::Command(command.to_owned()),
    }
}

#[test]
fn a_cron_begins_once_the_build_under_deletion_is_gone_and_is_refused() {
    let data = TempDir::new("agent-cron-deleted");
    let agent = built(&data, &procfile());
    deleted_as(&agent, || agent.one_off().run_cron(&due("ls"), "ls", "cron-1"));
    let lines = agent.apps.build_logs.collect(&BTreeMap::new(), 0).lines;
    let [said] = lines.as_slice() else { panic!("one line: {lines:?}") };
    assert!(refused(&said.text), "{said:?}");
}

/// "half": the agent stopped as it deleted the build. Its spec went first, and some of its folder is left.
#[test]
fn a_command_is_refused_on_what_is_left_of_a_build_whose_deletion_was_cut_short() {
    let data = TempDir::new("agent-run-half");
    let agent = built(&data, &procfile());
    crate::builds_here::remove_spec(data.path(), "prj_1", "rev_1").unwrap();
    let (outcome, code, lines) = ran(&agent, "ls");
    assert!(refused(&outcome.unwrap_err()));
    assert_eq!((code, lines), (None, Vec::new()));
}

/// It ran as if the build had no settings: at the top of the build whatever its root directory, and on the server where
/// the app has an image.
#[test]
fn a_command_is_not_run_on_a_build_whose_settings_cannot_be_read_and_says_which_file_and_why() {
    for cannot_be_read in [unreadable, there_and_unreadable] {
        let data = TempDir::new("agent-run-unread");
        let agent = built(&data, &procfile());
        let kept = data.path().join("builds/prj_1/rev_1.deploy.json");
        cannot_be_read(&kept);
        let says_why = |said: &str| said.contains(&*kept.to_string_lossy()) && said.contains("os error");

        let (outcome, code, lines) = ran(&agent, "touch ../../ran");
        let said = outcome.unwrap_err();
        assert!(says_why(&said), "{said}");
        assert_eq!((code, lines), (None, Vec::new()));

        let command = "touch ../../ran";
        agent.one_off().run_cron(&due(command), command, "cron-1");
        let lines = agent.apps.build_logs.collect(&BTreeMap::new(), 0).lines;
        let [line] = lines.as_slice() else { panic!("one line: {lines:?}") };
        assert!(
            line.text.starts_with("could not run `touch ../../ran`: ") && says_why(&line.text),
            "{line:?}"
        );

        let (one_off, copy) = (agent.one_off(), data.path().join("runs/job_8"));
        let begun = one_off.begin("prj_1", "rev_1", |_, _| Ok(())).unwrap();
        let log = copy.with_extension("log");
        assert!(one_off.run_in_copy("prj_1", "rev_1", command, &begun, &copy, &log).is_err());
        assert!(!copy.exists(), "no copy of the build is made");
        assert!(!data.path().join("ran").exists());
    }
}
