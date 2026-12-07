//! The runtime with gVisor's runsc making its containers (decision 0107): the contract every runtime passes, and
//! what gVisor adds to runc's isolation. They run where runsc is installed, as root, as CI always does; `cargo xtask`
//! leaves them out, loudly, where runsc is not.

use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::Path;
use std::process::Command;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

use weft_domain::{AppLimits, EnvTarget};
use weft_ports::{ProcessStatus, Runtime};
use weft_testkit::TempDir;

use crate::host::Host;
use crate::runtime::tests::{Fixture, build, eventually, memory_limit, output_of, spec};
use crate::{BuildContainers, Engine, RuncRuntime};

/// The platform gVisor runs on here, found once: runsc's default where it runs a container, `ptrace` where not.
fn engine() -> Engine {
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

fn fixture() -> Fixture {
    let engine = engine();
    fixture_with(|dir, cgroups| RuncRuntime::with_engine(dir, cgroups, engine))
}

fn contract() -> (RuncRuntime, Fixture) {
    let mut fixture = fixture();
    (fixture.runtime.take().unwrap(), fixture)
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
    let why = || explain(&fixture, "prj_1.rev_1.web");
    assert!(!said.contains("the-agents-own") && !said.contains("<h1>rev_2</h1>"), "{said}");
    assert!(said.ends_with("done\n"), "{said:?}\n{}", why());
    assert_eq!(said.matches("No such file").count(), 3, "{said:?}\n{}", why());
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

#[test]
fn holds_the_app_to_its_limits_and_raises_them_in_place() {
    let fixture = fixture();
    let runtime = fixture.runtime();
    let build = build(&fixture, "rev_1");
    runtime.start(&spec("prj_1.rev_1.web", "echo started; sleep 60", &build)).unwrap();
    assert_eq!(memory_limit(&fixture, "prj_1.rev_1.web"), Some(256 * 1024 * 1024));
    runtime.limit("prj_1.rev_1.web", AppLimits::for_environment(EnvTarget::Production)).unwrap();
    assert_eq!(memory_limit(&fixture, "prj_1.rev_1.web"), Some(512 * 1024 * 1024));
    assert_eq!(runtime.processes(), [("prj_1.rev_1.web".to_owned(), ProcessStatus::Running)]);
    let waited = Instant::now();
    while runtime.read_output("prj_1.rev_1.web", 0).0 != "started\n" {
        let said = runtime.read_output("prj_1.rev_1.web", 0).0;
        let why = || explain(&fixture, "prj_1.rev_1.web");
        assert!(waited.elapsed() < Duration::from_secs(10), "it said {said:?} in 10 s\n{}", why());
        std::thread::sleep(Duration::from_millis(50));
    }
}

#[test]
fn says_why_a_frozen_app_is_stopped_rather_than_snapshotted() {
    let fixture = fixture();
    assert_eq!(fixture.runtime().snapshots(), Err(crate::snapshot::UNDER_GVISOR.to_owned()));
}

#[test]
fn runs_each_build_command_under_gvisor_and_leaves_nothing_behind() {
    let dir = TempDir::new("gvisor-builds");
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
    assert_eq!(fixture.runtime().processes(), []);
}

/// What runsc, the container's cgroup and the kernel said of `id`: for a test under gVisor that fails, to say why.
fn explain(fixture: &Fixture, id: &str) -> String {
    let runtime = fixture.runtime();
    let log = runtime.log(id);
    let mut said = vec![
        format!("engine: {}", runtime.engine().describe()),
        format!("its log: {:?} bytes", std::fs::metadata(&log).map(|m| m.len())),
        format!("runsc list: {:?}", runtime.oci.list()),
        format!("runsc state: {:?}", runtime.call(["state", id])),
    ];
    let group = Path::new(fixture.cgroups.trim_start_matches('/')).join(id);
    let root = Path::new("/sys/fs/cgroup");
    let v2 = ["memory.events", "memory.peak", "pids.events", "pids.peak", "cpu.stat", "cgroup.procs"];
    let v1 = [("memory", "memory.max_usage_in_bytes"), ("memory", "memory.failcnt"), ("pids", "pids.events")];
    let files = v2.iter().map(|file| root.join(&group).join(file));
    for path in files.chain(v1.iter().map(|(controller, file)| root.join(controller).join(&group).join(file)))
    {
        if let Ok(text) = std::fs::read_to_string(&path) {
            said.push(format!("{}: {}", path.display(), text.trim().replace('\n', ", ")));
        }
    }
    let mut logs: Vec<_> = std::fs::read_dir(crate::cli::tests::debug_log(&runtime.oci.state))
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .collect();
    logs.sort();
    for path in logs {
        let text = std::fs::read_to_string(&path).unwrap_or_default();
        let telling = |line: &&str| {
            line.starts_with('W')
                || line.starts_with('E')
                || ["exit", "Exit", "signal", "kill"].iter().any(|w| line.contains(w))
        };
        let lines: Vec<&str> = text.lines().filter(telling).collect();
        let last: Vec<&str> = lines.iter().rev().take(12).rev().copied().collect();
        said.push(format!("{}:\n  {}", path.display(), last.join("\n  ")));
    }
    if let Ok(dmesg) = Command::new("dmesg").output() {
        let text = String::from_utf8_lossy(&dmesg.stdout).into_owned();
        let last: Vec<&str> = text.lines().rev().take(10).collect();
        said.push(format!("dmesg, last first:\n  {}", last.join("\n  ")));
    }
    said.join("\n")
}
