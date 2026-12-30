//! These make real containers, so they run as root: `cargo xtask` runs them under `sudo` when it is not root,
//! and CI always does. Each test's containers are under a cgroup of their own, removed when it ends.

use std::os::unix::fs::PermissionsExt;
use std::sync::atomic::AtomicU32;

use weft_domain::EnvTarget;
use weft_testkit::TempDir;

use super::*;

/// A runtime in a folder of its own, with its containers' cgroups under one of their own.
pub(crate) struct Fixture {
    pub(crate) runtime: Option<RuncRuntime>,
    pub(crate) cgroups: String,
    pub(crate) dir: TempDir,
}

impl Fixture {
    pub(crate) fn runtime(&self) -> &RuncRuntime {
        self.runtime.as_ref().unwrap()
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        drop(self.runtime.take());
        // The containers' cgroups went with them; their parent goes now, in every hierarchy.
        let parent = self.cgroups.trim_start_matches('/');
        for hierarchy in std::fs::read_dir("/sys/fs/cgroup").unwrap().flatten() {
            drop(std::fs::remove_dir(hierarchy.path().join(parent)));
        }
        drop(std::fs::remove_dir(Path::new("/sys/fs/cgroup").join(parent)));
    }
}

pub(crate) fn fixture() -> Fixture {
    static COUNT: AtomicU32 = AtomicU32::new(0);
    assert!(
        Host::probe(Path::new("/var/lib/weft")).root,
        "these tests make containers and run as root: `cargo xtask gates` runs them under sudo"
    );
    let cgroups = format!("/weft-tests/{}-{}", std::process::id(), COUNT.fetch_add(1, Ordering::SeqCst));
    let dir = TempDir::new("runc-runtime");
    let runtime = RuncRuntime::new(dir.path().join("run"), &cgroups).unwrap();
    Fixture { runtime: Some(runtime), cgroups, dir }
}

fn contract() -> (RuncRuntime, Fixture) {
    let mut fixture = fixture();
    (fixture.runtime.take().unwrap(), fixture)
}

weft_testkit::runtime_contract!(contract());

pub(crate) fn spec(id: &str, command: &str, build: &Path) -> ProcessSpec {
    ProcessSpec {
        id: id.to_owned(),
        command: command.to_owned(),
        build: build.to_path_buf(),
        dir: build.to_path_buf(),
        env: vec![("GREETING".to_owned(), "hello".to_owned())],
        limits: AppLimits::for_environment(EnvTarget::Preview),
        image: None,
        toolchain: Vec::new(),
        calls: None,
        service: None,
    }
}

/// A build folder, as the agent keeps them, with one file in it.
pub(crate) fn build(fixture: &Fixture, revision: &str) -> PathBuf {
    let build = fixture.dir.path().join("builds/prj_1").join(revision);
    std::fs::create_dir_all(&build).unwrap();
    std::fs::write(build.join("index.html"), format!("<h1>{revision}</h1>\n")).unwrap();
    build
}

/// Waits for `condition`, failing after ten seconds.
pub(crate) fn eventually(mut condition: impl FnMut() -> bool) {
    let started = Instant::now();
    while !condition() {
        assert!(started.elapsed() < Duration::from_secs(10), "never happened");
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// Runs `command` in a container until it exits, and answers what it printed.
pub(crate) fn output_of(fixture: &Fixture, command: &str) -> String {
    let runtime = fixture.runtime();
    let build = build(fixture, "rev_1");
    runtime.start(&spec("prj_1.rev_1.web", command, &build)).unwrap();
    eventually(|| matches!(runtime.processes().unwrap().first(), Some((_, ProcessStatus::Exited { .. }))));
    runtime.read_output("prj_1.rev_1.web", 0).0
}

#[test]
fn runs_the_app_in_its_build_with_its_variables_as_an_unprivileged_user() {
    let fixture = fixture();
    let said = output_of(&fixture, "echo \"$GREETING from $(id -u)\"; cat index.html");
    assert_eq!(said, "hello from 65534\n<h1>rev_1</h1>\n", "a build that is root's runs as nobody");
}

/// An agent that keeps its data private (a umask of 077, as `tools/e2e` runs it) still makes containers whose
/// app can reach its own build: the test runs itself again under that umask, and the run there is the test.
#[test]
fn an_app_reaches_its_build_when_the_agent_keeps_its_data_private() {
    const AGAIN: &str = "WEFT_TEST_UNDER_UMASK_077";
    if std::env::var_os(AGAIN).is_none() {
        let test = "runtime::tests::an_app_reaches_its_build_when_the_agent_keeps_its_data_private";
        let ran = Command::new("sh")
            .args(["-c", "umask 077 && exec \"$0\" --exact \"$1\" --nocapture"])
            .arg(std::env::current_exe().unwrap())
            .arg(test)
            .env(AGAIN, "1")
            .output()
            .unwrap();
        let said = String::from_utf8_lossy(&ran.stdout);
        assert!(
            ran.status.success() && said.contains("1 passed"),
            "{said}{}",
            String::from_utf8_lossy(&ran.stderr)
        );
        return;
    }
    let fixture = fixture();
    let private = fixture.dir.path().join("builds");
    std::fs::create_dir_all(&private).unwrap();
    assert_eq!(
        std::fs::metadata(&private).unwrap().permissions().mode() & 0o777,
        0o700,
        "not under umask 077"
    );
    let build = build(&fixture, "rev_1");
    std::fs::set_permissions(&build, std::fs::Permissions::from_mode(0o755)).unwrap();
    std::fs::set_permissions(build.join("index.html"), std::fs::Permissions::from_mode(0o644)).unwrap();
    assert_eq!(output_of(&fixture, "cat index.html"), "<h1>rev_1</h1>\n");
}

#[test]
fn an_app_cannot_read_the_agents_token_or_another_apps_build() {
    let fixture = fixture();
    let token = fixture.dir.path().join("etc-weft/agent.env");
    std::fs::create_dir_all(token.parent().unwrap()).unwrap();
    std::fs::write(&token, "WEFT_AGENT_TOKEN=the-agents-own").unwrap();
    let other = build(&fixture, "rev_2");
    let said = output_of(
        &fixture,
        &format!("cat {} {}/index.html; ls /etc/weft; echo done", token.display(), other.display()),
    );
    assert!(!said.contains("the-agents-own") && !said.contains("<h1>rev_2</h1>"), "{said}");
    assert!(said.ends_with("done\n"), "{said}");
    assert_eq!(said.matches("No such file").count(), 3, "{said}");
}

#[test]
fn an_app_sees_only_its_own_processes_and_has_no_privileges() {
    let fixture = fixture();
    let said = output_of(
        &fixture,
        "ls /proc | grep -c '^[0-9]'; grep -E '^(CapEff|CapBnd|NoNewPrivs)' /proc/self/status; touch /usr/x",
    );
    let mut lines = said.lines();
    let seen: u32 = lines.next().unwrap().parse().unwrap();
    assert!(seen < 8, "it sees {seen} processes");
    assert!(
        said.contains("CapEff:\t0000000000000000") && said.contains("CapBnd:\t0000000000000000"),
        "{said}"
    );
    assert!(said.contains("NoNewPrivs:\t1"), "{said}");
    assert!(said.contains("Read-only file system"), "{said}");
}

#[test]
fn an_app_that_uses_more_memory_than_it_may_is_stopped() {
    // One line of 600 MB, which `tail` must hold whole: more than the preview's 256 MB.
    let command = "head -c 600m /dev/zero | tail > /dev/null; echo \"tail ended with $?\"";
    let said = memory_stops::output_once_filled(&fixture(), command);
    assert!(said.contains("tail ended with 137"), "killed for its memory: {said}");
}

#[test]
fn checks_that_it_can_make_a_container_and_leaves_none_behind() {
    let fixture = fixture();
    let runtime = fixture.runtime();
    assert_eq!(runtime.check(), Ok(()));
    assert!(runtime.list().unwrap().is_empty(), "the test container is removed");
    assert_eq!(runtime.processes().unwrap(), []);
}

/// What a shell does once a fork is refused differs (dash stops, bash tries again for a while), so this waits for
/// the refusal in the app's output and reads the count from the kernel, rather than waiting for the app to end.
/// The app has memory to spare, so its process limit is what stops it: on cgroup v2, where the kernel's own
/// memory for each process is counted too, a preview's 256 MB runs out first, and each fork near it is slow.
#[test]
fn a_fork_bomb_stays_inside_its_app() {
    let fixture = fixture();
    let runtime = fixture.runtime();
    let build = build(&fixture, "rev_1");
    let bomb = "i=0; while [ $i -lt 100 ]; do sleep 30 & i=$((i+1)); done; echo spawned; wait";
    let limits = AppLimits { memory_mb: 1024, cpu_millis: 1000, pids: 64 };
    runtime.start(&ProcessSpec { limits, ..spec("prj_1.rev_1.web", bomb, &build) }).unwrap();
    let said = || runtime.read_output("prj_1.rev_1.web", 0).0;
    let processes = || cgroup(&fixture, "prj_1.rev_1.web", "pids", "pids.current", "pids.current");
    let started = Instant::now();
    while !said().to_lowercase().contains("fork") {
        let report = || {
            let limit = cgroup(&fixture, "prj_1.rev_1.web", "pids", "pids.max", "pids.max");
            format!(
                "it said {:?}; {:?} processes of {limit:?}; {:?}",
                said(),
                processes(),
                runtime.processes().unwrap()
            )
        };
        assert!(
            started.elapsed() < Duration::from_secs(20),
            "the 65th process was never refused: {}",
            report()
        );
        std::thread::sleep(Duration::from_millis(50));
    }
    let held = processes().and_then(|count| count.parse::<u32>().ok());
    assert!(held.is_some_and(|count| count <= 64), "at most 64 processes in its cgroup, not {held:?}");
}

/// A file of a container's cgroup, as the kernel keeps it: `v1` under the controller's own hierarchy, `v2` in the
/// unified one.
pub(crate) fn cgroup(fixture: &Fixture, id: &str, controller: &str, v1: &str, v2: &str) -> Option<String> {
    let group = format!("{}/{id}", fixture.cgroups.trim_start_matches('/'));
    let v1 = Path::new("/sys/fs/cgroup").join(controller).join(&group).join(v1);
    let v2 = Path::new("/sys/fs/cgroup").join(&group).join(v2);
    let text = std::fs::read_to_string(v1).or_else(|_| std::fs::read_to_string(v2)).ok()?;
    Some(text.trim().to_owned())
}

/// The memory limit of a container, as the kernel holds it (cgroup v1 or v2).
pub(crate) fn memory_limit(fixture: &Fixture, id: &str) -> Option<u64> {
    cgroup(fixture, id, "memory", "memory.limit_in_bytes", "memory.max")?.parse().ok()
}

#[test]
fn raises_a_running_apps_limits_without_restarting_it() {
    let fixture = fixture();
    let runtime = fixture.runtime();
    let build = build(&fixture, "rev_1");
    runtime.start(&spec("prj_1.rev_1.web", "echo started; sleep 60", &build)).unwrap();
    assert_eq!(memory_limit(&fixture, "prj_1.rev_1.web"), Some(256 * 1024 * 1024));
    runtime.limit("prj_1.rev_1.web", AppLimits::for_environment(EnvTarget::Production)).unwrap();
    assert_eq!(memory_limit(&fixture, "prj_1.rev_1.web"), Some(512 * 1024 * 1024));
    assert_eq!(runtime.processes().unwrap(), [("prj_1.rev_1.web".to_owned(), ProcessStatus::Running)]);
    eventually(|| runtime.read_output("prj_1.rev_1.web", 0).0 == "started\n");
}

#[test]
fn passes_term_on_so_an_app_stops_at_once() {
    let fixture = fixture();
    let runtime = fixture.runtime();
    let build = build(&fixture, "rev_1");
    let command = "trap 'echo bye >said; exit 0' TERM; echo up; while true; do sleep 0.1; done";
    runtime.start(&spec("prj_1.rev_1.web", command, &build)).unwrap();
    eventually(|| runtime.read_output("prj_1.rev_1.web", 0).0 == "up\n");
    let started = Instant::now();
    runtime.stop("prj_1.rev_1.web").unwrap();
    assert!(
        started.elapsed() < Duration::from_secs(2),
        "it waited for the grace period: {:?}",
        started.elapsed()
    );
    assert_eq!(std::fs::read_to_string(build.join("said")).unwrap(), "bye\n");
    assert_eq!(memory_limit(&fixture, "prj_1.rev_1.web"), None, "its cgroup went with it");
    assert!(super::kept::kept(&fixture).is_empty(), "and what it printed, and all else kept of it");
}

#[test]
fn takes_over_what_an_earlier_runtime_left_running_and_keeps_it() {
    let mut fixture = fixture();
    let build = build(&fixture, "rev_1");
    let web = spec("prj_1.rev_1.web", "echo started; sleep 60", &build);
    fixture.runtime().start(&web).unwrap();
    fixture.runtime().hand_over();
    drop(fixture.runtime.take());
    let next = RuncRuntime::new(fixture.dir.path().join("run"), &fixture.cgroups).unwrap();
    assert_eq!(next.processes().unwrap(), [("prj_1.rev_1.web".to_owned(), ProcessStatus::Running)]);
    next.start(&web).unwrap();
    eventually(|| next.read_output("prj_1.rev_1.web", 0).0 == "started\n");
    // Started another way, it is replaced.
    next.start(&spec("prj_1.rev_1.web", "echo again; sleep 60", &build)).unwrap();
    eventually(|| next.read_output("prj_1.rev_1.web", 0).0 == "again\n");
    fixture.runtime = Some(next);
}

#[test]
fn holds_what_it_takes_over_to_the_limits_it_last_had() {
    let mut fixture = fixture();
    let web = spec("prj_1.rev_1.web", "sleep 60", &build(&fixture, "rev_1"));
    fixture.runtime().start(&web).unwrap();
    fixture.runtime().limit(&web.id, AppLimits::for_environment(EnvTarget::Production)).unwrap();
    fixture.runtime().hand_over();
    drop(fixture.runtime.take());
    // Lost meanwhile, as a restart of an agent's unit loses them where it is not root (decision 0078).
    let group = format!("{}/{}", fixture.cgroups.trim_start_matches('/'), web.id);
    let (v1, v2) = (
        format!("/sys/fs/cgroup/memory/{group}/memory.limit_in_bytes"),
        format!("/sys/fs/cgroup/{group}/memory.max"),
    );
    std::fs::write(v1, "314572800").or_else(|_| std::fs::write(v2, "314572800")).unwrap();
    fixture.runtime = Some(RuncRuntime::new(fixture.dir.path().join("run"), &fixture.cgroups).unwrap());
    assert_eq!(memory_limit(&fixture, &web.id), Some(512 * 1024 * 1024));
}

#[test]
fn reports_an_app_that_exits_with_the_end_of_its_output() {
    let fixture = fixture();
    output_of(&fixture, "echo boom >&2; exit 3");
    let status = fixture.runtime().processes().unwrap();
    assert_eq!(
        status,
        [(
            "prj_1.rev_1.web".to_owned(),
            ProcessStatus::Exited { code: None, output_tail: "boom".to_owned() }
        )]
    );
}

#[test]
fn says_why_a_container_could_not_start() {
    let fixture = fixture();
    let build = build(&fixture, "rev_1");
    let web = spec("prj_1.rev_1.web", "true", &build.join("missing"));
    let error = fixture.runtime().start(&web).unwrap_err().to_string();
    assert!(error.contains("missing"), "{error}");
    assert!(fixture.runtime().processes().unwrap().is_empty());
}

/// Says whether it has an io_uring open, after reading a file and listening, as a server does.
const URING: &str = r#"
const fs = require("fs");
fs.readFile(__filename, () => require("http").createServer().listen(0, "127.0.0.1", () => {
  const links = fs.readdirSync("/proc/self/fd").map((fd) => { try { return fs.readlinkSync(`/proc/self/fd/${fd}`); } catch { return ""; } });
  console.log(links.some((link) => link.includes("io_uring")) ? "io_uring open" : "no io_uring");
  process.exit(0);
}));
"#;

#[test]
fn runs_node_without_an_io_uring_which_the_kernel_refuses_it() {
    let fixture = fixture();
    std::fs::write(build(&fixture, "rev_1").join("uring.js"), URING).unwrap();
    // Node's libuv opens one whatever `UV_USE_IO_URING` says, and goes on without one when it is refused.
    let said = output_of(&fixture, "exec node uring.js");
    assert_eq!(said.trim(), "no io_uring", "{said}");
}

#[test]
fn shows_the_servers_sys_without_what_is_mounted_under_it() {
    let fixture = fixture();
    // Every mount under /sys in the container: its own cgroups, and nothing of the server's (configfs, debugfs).
    let said =
        output_of(&fixture, "cut -d' ' -f5 /proc/self/mountinfo | grep '^/sys/' | grep -v '^/sys/fs/cgroup'");
    assert_eq!(said.trim(), "/sys/firmware", "the server's own mounts came along: {said}");
}

#[test]
fn reads_what_a_running_app_has_used_from_its_cgroup() {
    let fixture = fixture();
    let runtime = fixture.runtime();
    let build = build(&fixture, "rev_1");
    let busy = "i=0; while [ $i -lt 100000 ]; do i=$((i+1)); done; echo done; sleep 60";
    runtime.start(&spec("prj_1.rev_1.web", busy, &build)).unwrap();
    eventually(|| runtime.read_output("prj_1.rev_1.web", 0).0 == "done\n");
    let used = runtime.usage("prj_1.rev_1.web").expect("its cgroup can be read");
    assert!(used.cpu_ms > 0 && used.memory_mb > 0, "{used:?}");
    runtime.stop("prj_1.rev_1.web").unwrap();
    assert_eq!(runtime.usage("prj_1.rev_1.web"), None);
}

#[test]
fn says_which_processes_a_running_app_is_from_its_cgroup() {
    let fixture = fixture();
    let runtime = fixture.runtime();
    let build = build(&fixture, "rev_1");
    runtime.start(&spec("prj_1.rev_1.web", "sleep 61 & sleep 62", &build)).unwrap();
    let command_lines = || -> Vec<String> {
        let pids = runtime.pids("prj_1.rev_1.web").unwrap_or_default();
        pids.iter()
            .filter_map(|pid| std::fs::read(format!("/proc/{pid}/cmdline")).ok())
            .map(|c| c.escape_ascii().to_string())
            .collect()
    };
    // The server's own pids, as the agent reads their open files: the app and what it started.
    eventually(|| {
        let lines = command_lines();
        lines.iter().any(|l| l.contains("sleep\\x0061")) && lines.iter().any(|l| l.contains("sleep\\x0062"))
    });
    assert!(!runtime.pids("prj_1.rev_1.web").unwrap().contains(&std::process::id()), "not the agent's own");
    assert_eq!(runtime.pids("prj_1.rev_2.web"), None, "an app it does not run");
    runtime.stop("prj_1.rev_1.web").unwrap();
    assert_eq!(runtime.pids("prj_1.rev_1.web"), None);
}
