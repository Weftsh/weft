//! The runtime with gVisor's runsc making its containers (decision 0107): the contract every runtime passes, and
//! what gVisor adds to runc's isolation. They run where runsc is installed, as root, as CI always does; `cargo xtask`
//! leaves them out, loudly, where runsc is not.

use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::Path;
use std::process::Command;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

use weft_domain::{AppLimits, EnvTarget};
use weft_ports::{ProcessStatus, Runtime};
use weft_testkit::TempDir;
use weft_testkit::time_that_ran::Limit;

use crate::host::Host;
use crate::runtime::memory_stops::{FILLS_WITHIN, output_once_filled};
use crate::runtime::tests::{Fixture, build, eventually, memory_limit, output_of, spec};
use crate::{BuildContainers, Engine, RuncRuntime};

/// The platform gVisor runs on here, found once: runsc's default where it runs a container, `ptrace` where not.
pub(crate) fn engine() -> Engine {
    static CHOSEN: OnceLock<Engine> = OnceLock::new();
    CHOSEN
        .get_or_init(|| {
            let probe = fixture_with(|dir, cgroups| RuncRuntime::gvisor(dir, cgroups, None));
            probe.runtime().engine().clone()
        })
        .clone()
}

fn fixture_with(make: impl FnOnce(&Path, &str) -> std::io::Result<RuncRuntime>) -> Fixture {
    static COUNT: AtomicU32 = AtomicU32::new(0);
    assert!(Host::probe(Path::new("/var/lib/weft")).root, "these tests make containers and run as root");
    let cgroups =
        format!("/weft-tests/gvisor-{}-{}", std::process::id(), COUNT.fetch_add(1, Ordering::SeqCst));
    let dir = TempDir::new("gvisor-runtime");
    let runtime = make(&dir.path().join("run"), &cgroups).unwrap();
    Fixture { runtime: Some(runtime), cgroups, dir }
}

/// A fixture whose test, when it fails, says what runsc said and what each app's output holds by then.
struct Explained(Fixture);

impl std::ops::Deref for Explained {
    type Target = Fixture;
    fn deref(&self) -> &Fixture {
        &self.0
    }
}

impl Drop for Explained {
    fn drop(&mut self) {
        if std::thread::panicking() {
            let fixture = &self.0;
            eprintln!(
                "{}",
                explain(&fixture.dir.path().join("run"), &fixture.cgroups, fixture.runtime.as_ref())
            );
        }
    }
}

/// The same, for a test that makes its own runner in `.0`.
struct Explains<'a>(&'a Path);

impl Drop for Explains<'_> {
    fn drop(&mut self) {
        if std::thread::panicking() {
            eprintln!("{}", explain(self.0, "", None));
        }
    }
}

fn fixture() -> Explained {
    let engine = engine();
    Explained(fixture_with(|dir, cgroups| RuncRuntime::with_engine(dir, cgroups, engine)))
}

fn contract() -> (RuncRuntime, Explained) {
    let mut fixture = fixture();
    (fixture.0.runtime.take().unwrap(), fixture)
}

weft_testkit::runtime_contract!(contract());

#[test]
fn runs_the_app_on_a_kernel_of_its_own_not_the_servers() {
    let fixture = fixture();
    assert!(fixture.runtime().engine().gvisor());
    let servers = Command::new("uname").arg("-r").output().unwrap().stdout;
    let said = output_of(&fixture, "uname -r; echo \"$GREETING from $(id -u)\"; cat index.html");
    let mut lines = said.lines();
    assert_ne!(lines.next().unwrap().as_bytes(), servers.trim_ascii(), "{said}");
    assert_eq!(
        lines.collect::<Vec<_>>(),
        ["hello from 65534", "<h1>rev_1</h1>"],
        "a root build runs as nobody"
    );
}

#[test]
fn an_app_cannot_read_the_agents_token_or_another_apps_build() {
    let fixture = fixture();
    let token = fixture.dir.path().join("etc-weft/agent.env");
    std::fs::create_dir_all(token.parent().unwrap()).unwrap();
    std::fs::write(&token, "WEFT_AGENT_TOKEN=the-agents-own").unwrap();
    let other = build(&fixture, "rev_2");
    let command = format!("cat {} {}/index.html; ls /etc/weft; echo done", token.display(), other.display());
    let said = output_of(&fixture, &command);
    assert!(!said.contains("the-agents-own") && !said.contains("<h1>rev_2</h1>"), "{said}");
    assert!(said.ends_with("done\n"), "{said:?}");
    assert_eq!(said.matches("No such file").count(), 3, "{said:?}");
}

#[test]
fn answers_on_the_loopback_where_the_router_reaches_it() {
    let fixture = fixture();
    let runtime = fixture.runtime();
    let build = build(&fixture, "rev_1");
    let port = 27_000 + u16::try_from(std::process::id() % 1_000).unwrap();
    let mut app = spec("prj_1.rev_1.web", "exec python3 -m http.server \"$PORT\" --bind 127.0.0.1", &build);
    app.env.push(("PORT".to_owned(), port.to_string()));
    runtime.start(&app).unwrap();
    let mut answer = String::new();
    eventually(|| {
        let Ok(mut stream) = TcpStream::connect(("127.0.0.1", port)) else { return false };
        answer.clear();
        stream.write_all(b"GET /index.html HTTP/1.0\r\n\r\n").is_ok()
            && stream.read_to_string(&mut answer).is_ok()
            && answer.contains("<h1>rev_1</h1>")
    });
    assert!(answer.starts_with("HTTP/1.0 200"), "{answer}");
}

/// Under gVisor too, an app is in a network of its own (decisions 0107, 0166), not on the server's.
#[test]
fn an_app_reaches_neither_another_app_nor_anything_else_on_the_servers_loopback() {
    crate::network::attacks::reaches_only_its_own_port(&fixture());
}

/// And reaches no cloud's metadata service, as under runc.
#[test]
fn an_app_never_reaches_a_clouds_metadata_service() {
    crate::network::attacks::reaches_no_metadata_service(&fixture());
}

/// And one an earlier agent started before networks refused it is refused it once taken over, as under runc.
#[test]
fn refuses_a_clouds_metadata_service_to_an_app_it_takes_over() {
    let engine = engine();
    crate::network::attacks::refuses_metadata_to_what_it_takes_over(&mut fixture().0, |dir, cgroups| {
        RuncRuntime::with_engine(dir, cgroups, engine)
    });
}

/// So it calls its team's other apps by name, as under runc (decision 0167).
#[test]
fn an_app_calls_its_teams_others_by_name_through_its_caller_port() {
    assert!(fixture().runtime().takes_calls());
    crate::calls_tests::calls_by_name(&fixture());
}

/// And each build command, in one of its own.
#[test]
fn a_build_reaches_no_app_and_only_the_proxy_the_server_names() {
    crate::builds::network_tests::reaches_only_the_proxy(crate::builds::tests::fixture_on(engine()));
}

#[test]
fn a_build_never_reaches_a_clouds_metadata_service() {
    crate::builds::network_tests::reaches_no_metadata_service(&crate::builds::tests::fixture_on(engine()));
}

#[test]
fn a_command_that_runs_as_the_app_reaches_its_service_by_name_and_a_builds_command_does_not() {
    let fixture = crate::builds::tests::fixture_on(engine());
    crate::builds::services::tests::reaches_its_service_and_a_build_does_not(&fixture);
}

/// To the server the sandbox is what takes the memory: it is stopped with all that runs in it, and the app has ended.
#[test]
fn an_app_that_takes_more_memory_than_it_may_is_counted_as_stopped_for_it() {
    let fixture = fixture();
    // It sleeps for longer than the wait, so within it nothing but the stop ends the app.
    let sleeps = 2 * FILLS_WITHIN.as_secs();
    output_once_filled(&fixture, &format!("head -c 600m /dev/zero | tail > /dev/null; exec sleep {sleeps}"));
    let told = fixture.runtime().memory_stops("prj_1.rev_1.web").expect("its cgroup can be read");
    assert!(told.over_since(&weft_ports::MemoryStops::default()), "{told:?}");
}

#[test]
fn holds_the_app_to_its_limits_and_raises_them_in_place() {
    let fixture = fixture();
    let runtime = fixture.runtime();
    let build = build(&fixture, "rev_1");
    runtime.start(&spec("prj_1.rev_1.web", "echo started; sleep 60", &build)).unwrap();
    assert_eq!(memory_limit(&fixture, "prj_1.rev_1.web"), Some(256 * 1024 * 1024));
    runtime.limit("prj_1.rev_1.web", AppLimits::for_environment(EnvTarget::Production)).unwrap();
    assert_eq!(memory_limit(&fixture, "prj_1.rev_1.web"), Some(512 * 1024 * 1024));
    assert_eq!(runtime.processes().unwrap(), [("prj_1.rev_1.web".to_owned(), ProcessStatus::Running)]);
    let limit = Limit::of(Duration::from_secs(10));
    while runtime.read_output("prj_1.rev_1.web", 0).0 != "started\n" {
        let said = runtime.read_output("prj_1.rev_1.web", 0).0;
        assert!(!limit.is_over(), "it said {said:?} in 10 s");
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// runsc mounts a network namespace of its own in its state folder (`null-netns`); a test's folder that kept it would
/// stay for good, and a later test given the same name, by a process id come round again, would start in it.
#[test]
fn leaves_nothing_mounted_in_its_folder_once_dropped() {
    let fixture = fixture();
    let dir = fixture.dir.path().to_owned();
    assert_eq!(output_of(&fixture, "echo ran"), "ran\n");
    drop(fixture);
    let mounts = std::fs::read_to_string("/proc/self/mountinfo").unwrap();
    let inside =
        mounts.lines().filter_map(|line| line.split(' ').nth(4)).filter(|at| Path::new(at).starts_with(&dir));
    assert_eq!(inside.collect::<Vec<_>>(), Vec::<&str>::new());
    assert!(!dir.exists(), "{} is still there", dir.display());
}

#[test]
fn says_why_a_frozen_app_is_stopped_rather_than_snapshotted() {
    let fixture = fixture();
    assert_eq!(fixture.runtime().snapshots(), Err(crate::snapshot::UNDER_GVISOR.to_owned()));
}

#[test]
fn runs_each_build_command_under_gvisor_and_leaves_nothing_behind() {
    let dir = TempDir::new("gvisor-builds");
    let _explains = Explains(dir.path());
    let cgroups = format!("/weft-tests/gvisor-builds-{}", std::process::id());
    let runner =
        BuildContainers::with_engine(dir.path(), &cgroups, Box::new(crate::builds::tests::Sh), engine())
            .unwrap();
    assert_eq!(runner.check(), Ok(()));
    assert_eq!(runner.oci.list().unwrap().len(), 0);
    for hierarchy in std::fs::read_dir("/sys/fs/cgroup").unwrap().flatten() {
        drop(std::fs::remove_dir(hierarchy.path().join(cgroups.trim_start_matches('/')).join("builds")));
        drop(std::fs::remove_dir(hierarchy.path().join(cgroups.trim_start_matches('/'))));
    }
}

#[test]
fn says_why_where_gvisor_cannot_run_and_leaves_no_container() {
    let platform = Some("no-such-platform".to_owned());
    let fixture =
        fixture_with(|dir, cgroups| RuncRuntime::with_engine(dir, cgroups, Engine::Gvisor { platform }));
    let said = fixture.runtime().check();
    assert!(said.as_ref().is_err_and(|why| why.contains("no-such-platform")), "{said:?}");
    // runsc refuses every call on that platform, `list` too: asked on one it runs on.
    let state = fixture.runtime().oci.state.clone();
    assert_eq!(crate::cli::Oci { engine: engine(), state, rootless: false }.list().unwrap().len(), 0);
}

#[test]
fn says_that_an_app_from_a_dockerfile_does_not_run_under_gvisor_yet() {
    let fixture = fixture();
    let build = build(&fixture, "rev_1");
    let rootfs = build.join(".weft-image/rootfs");
    let nc = crate::image::tests::image_of("/usr/bin/nc", &rootfs);
    let config = weft_domain::ImageConfig { entrypoint: vec![nc], ..weft_domain::ImageConfig::default() };
    let image = weft_ports::ImageProcess { rootfs, config, port: 27_999 };
    let spec = weft_ports::ProcessSpec { image: Some(image), ..spec("prj_1.rev_1.web", "", &build) };
    let refused = fixture.runtime().start(&spec).unwrap_err().to_string();
    assert!(refused.contains(crate::image::UNDER_GVISOR), "{refused}");
    assert_eq!(fixture.runtime().processes().unwrap(), []);
}

/// What runsc, each container's cgroup and the kernel said, and what each app's output holds by now: for a test
/// under gVisor that fails, to say why.
fn explain(run: &Path, cgroups: &str, runtime: Option<&RuncRuntime>) -> String {
    let mut said = Vec::new();
    if let Some(runtime) = runtime {
        said.push(format!("engine: {}", runtime.engine().describe()));
        said.push(format!("runsc list now: {:?}", runtime.oci.list()));
    }
    let mut outputs: Vec<_> =
        std::fs::read_dir(run).into_iter().flatten().flatten().map(|e| e.path()).collect();
    outputs.retain(|path| path.extension().is_some_and(|e| e == "log"));
    outputs.sort();
    let root = Path::new("/sys/fs/cgroup");
    for output in outputs {
        let id = output.file_stem().unwrap_or_default().to_string_lossy().into_owned();
        let text = std::fs::read(&output).unwrap_or_default();
        said.push(format!("{id}'s output now: {:?}", String::from_utf8_lossy(&text[..text.len().min(400)])));
        let group = Path::new(cgroups.trim_start_matches('/')).join(&id);
        let v2 = ["memory.events", "memory.peak", "pids.events", "pids.peak", "cgroup.procs"];
        let v1 =
            [("memory", "memory.max_usage_in_bytes"), ("memory", "memory.failcnt"), ("pids", "pids.events")];
        let files = v2.iter().map(|file| root.join(&group).join(file));
        for path in
            files.chain(v1.iter().map(|(controller, file)| root.join(controller).join(&group).join(file)))
        {
            if let Ok(text) = std::fs::read_to_string(&path) {
                said.push(format!("  {}: {}", path.display(), text.trim().replace('\n', ", ")));
            }
        }
    }
    // One file per runsc command: the last of those that warned or failed, with what they said.
    let mut logs: Vec<_> = std::fs::read_dir(run.join("runsc-debug"))
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .collect();
    logs.sort();
    let telling = |line: &&str| line.starts_with('W') || line.starts_with('E');
    let warned: Vec<(std::path::PathBuf, Vec<String>)> = logs
        .iter()
        .cloned()
        .map(|path| {
            let text = std::fs::read_to_string(&path).unwrap_or_default();
            let lines = text.lines().filter(telling).map(str::to_owned).collect::<Vec<_>>();
            (path, lines)
        })
        .filter(|(_, lines)| !lines.is_empty())
        .collect();
    for (path, lines) in warned.iter().rev().take(25).rev() {
        let last: Vec<&str> = lines.iter().rev().take(6).rev().map(String::as_str).collect();
        said.push(format!(
            "{}:\n  {}",
            path.file_name().unwrap_or_default().to_string_lossy(),
            last.join("\n  ")
        ));
    }
    // The last sandbox and gofer runsc started, at every level: how one ended is in its last lines.
    for kind in [".boot.txt", ".gofer.txt"] {
        if let Some(path) = logs.iter().rev().find(|path| path.to_string_lossy().ends_with(kind)) {
            let text = std::fs::read_to_string(path).unwrap_or_default();
            let last: Vec<&str> = text.lines().rev().take(20).collect::<Vec<_>>().into_iter().rev().collect();
            let cut: Vec<String> = last.iter().map(|line| line.chars().take(300).collect()).collect();
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            said.push(format!("{name}, its last lines:\n  {}", cut.join("\n  ")));
            // A sentry that panicked or dumped its stacks: what it said just before its first goroutine, its settings
            // (config.go's lines, one of which names "PanicLog") left out.
            let lines: Vec<&str> = text.lines().filter(|line| !line.contains("config.go")).collect();
            let panicked = ["panic:", "fatal error:", "unexpected fault", "SIGSEGV", "SIGBUS"];
            let first =
                lines.iter().position(|line| panicked.iter().any(|word| line.contains(word))).or_else(|| {
                    lines.iter().position(|line| {
                        line.trim_start().starts_with("goroutine ") && line.trim_end().ends_with("]:")
                    })
                });
            if let Some(at) = first {
                let from = at.saturating_sub(30);
                let what: Vec<String> =
                    lines.iter().skip(from).take(42).map(|line| line.chars().take(300).collect()).collect();
                said.push(format!("{name}, before its first goroutine:\n  {}", what.join("\n  ")));
            }
        }
    }
    said.extend(the_server_now());
    said.join("\n")
}

/// What the server says of itself as a test fails: its uptime (to read dmesg's times against), runsc's processes,
/// and what its journal and kernel said last.
fn the_server_now() -> Vec<String> {
    let mut said = Vec::new();
    said.push(format!("uptime: {}", std::fs::read_to_string("/proc/uptime").unwrap_or_default().trim()));
    if let Ok(ps) = Command::new("ps").args(["-eo", "pid,ppid,pgid,sid,etimes,stat,args"]).output() {
        let text = String::from_utf8_lossy(&ps.stdout).into_owned();
        let runsc: Vec<&str> = text.lines().filter(|line| line.contains("runsc")).take(30).collect();
        let cut: Vec<String> = runsc.iter().map(|line| line.chars().take(160).collect()).collect();
        said.push(format!("runsc's processes now:\n  {}", cut.join("\n  ")));
    }
    let mut journal = Command::new("journalctl");
    journal.args(["-o", "short-precise", "--no-pager", "--since", "-1min"]);
    if let Ok(journal) = journal.output() {
        let text = String::from_utf8_lossy(&journal.stdout).into_owned();
        let words = ["kill", "Kill", "runsc", "oom", "weft", "segfault", "trap", "signal"];
        let last: Vec<&str> =
            text.lines().filter(|line| words.iter().any(|w| line.contains(w))).rev().take(30).collect();
        said.push(format!("the journal's last minute, last first:\n  {}", last.join("\n  ")));
    }
    if let Ok(dmesg) = Command::new("dmesg").output() {
        let text = String::from_utf8_lossy(&dmesg.stdout).into_owned();
        let last: Vec<&str> = text.lines().rev().take(8).collect();
        said.push(format!("dmesg, last first:\n  {}", last.join("\n  ")));
    }
    said
}

#[path = "gvisor_not_root_tests.rs"]
pub(crate) mod not_root;
