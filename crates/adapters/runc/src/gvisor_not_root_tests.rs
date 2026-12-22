//! gVisor under an agent that is not root, as an installed server's agent is (decisions 0047, 0107): runsc is started
//! inside the namespaces pasta made for the container, as the agent's own user. These tests run as root, so, as the
//! delegation tests do, the adapter writes the bundle and the command that runs its engine, and the test runs that
//! command as `nobody`, the agent's user here, whose pasta made the network. gVisor's platform is chosen as such an
//! agent chooses it, by a check started the same way (`engine`).

use std::fs::File;
use std::net::{Ipv4Addr, SocketAddr, TcpListener};
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::Path;
use std::process::Command;
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use weft_ports::ProcessSpec;

use super::{Explained, fixture_with};
use crate::check::{ANYWHERE, CHECK, GRACE};
use crate::config::NOBODY;
use crate::isolation::{Forwards, Joined, Joins, connect};
use crate::network::attacks::{ASK_AGAIN, PROBE, answers, came_to, free_app_port};
use crate::runtime::tests::{build, eventually, spec};
use crate::{Engine, RuncRuntime};

/// gVisor's platform for an agent that is not root, chosen as `RuncRuntime::gvisor` chooses one for it: runsc's own
/// default where a check started as that agent starts its containers (rootless, as `nobody`, inside the network its
/// pasta made) says its word, and else `ptrace`. One chosen as root may run only as root: runsc 20261207.2's default,
/// systrap, does in this cloud sandbox's nested virtual machine, where it never runs a rootless sandbox's app.
pub(crate) fn engine() -> Engine {
    static CHOSEN: OnceLock<Engine> = OnceLock::new();
    CHOSEN
        .get_or_init(|| {
            let default = Engine::Gvisor { platform: None };
            if says_its_word(&default) {
                default
            } else {
                Engine::Gvisor { platform: Some(ANYWHERE.to_owned()) }
            }
        })
        .clone()
}

/// Whether a check started on `engine` as an agent that is not root starts it says its word within an agent's grace.
fn says_its_word(engine: &Engine) -> bool {
    let fixture = as_agent_not_root(engine.clone());
    let check = spec("weft-check", CHECK, &build(&fixture, "check"));
    let Ok(_removed) = start_as_nobody(&fixture, &check, None) else { return false };
    let said = || weft_os::output::read(&fixture.runtime().log(&check.id), 0).0.contains("weft-check");
    let started = Instant::now();
    while !said() && started.elapsed() < GRACE {
        std::thread::sleep(Duration::from_millis(50));
    }
    said()
}

/// A runtime as an agent that is not root has, on `engine`.
fn as_agent_not_root(engine: Engine) -> Explained {
    Explained(fixture_with(|dir, cgroups| {
        let mut runtime = RuncRuntime::with_engine(dir, cgroups, engine)?;
        runtime.host.root = false;
        (runtime.host.uid, runtime.host.gid) = NOBODY;
        runtime.oci.rootless = true;
        // As an agent that systemd handed no cgroup: its containers are held to no limits (the delegation tests hold
        // them where it is handed one).
        runtime.cgroups = Err("handed no cgroup".to_owned());
        as_its_own_user(&mut runtime);
        Ok(runtime)
    }))
}

/// Starts `process` as an agent that is not root does: its network made by pasta as the agent's user, forwarding
/// `inward`, runsc started inside it as that user, and everything the agent keeps its user's, as an installed agent's
/// is. Answers what removes it, or what its command said when it failed.
fn start_as_nobody<'a>(
    fixture: &'a Explained,
    process: &'a ProcessSpec,
    inward: Option<(u16, u16)>,
) -> Result<Removed<'a>, String> {
    let runtime = fixture.runtime();
    runtime.prepare(process).unwrap();
    let forwards = Forwards { inward, outward: Vec::new(), caller: None };
    let made = connect(&runtime.bundle(&process.id), NOBODY, (true, true), &forwards).unwrap();
    let removed = Removed { runtime, id: &process.id };
    let joined = Joined { joins: Joins::StartedInside, ..made };
    runtime.write_config(process, Some(&joined)).unwrap();
    std::fs::set_permissions(fixture.dir.path(), std::fs::Permissions::from_mode(0o755)).unwrap();
    let chown = Command::new("chown").arg("-R").arg("65534:65534").arg(fixture.dir.path()).status().unwrap();
    assert!(chown.success());
    let log = File::options().append(true).open(runtime.log(&process.id)).unwrap();
    let mut run = as_nobody(&runtime.run_command(process, Some(&joined)));
    let ran = run.stdout(log.try_clone().unwrap()).stderr(log).status().unwrap();
    if ran.success() { Ok(removed) } else { Err(weft_os::output::tail(&runtime.log(&process.id))) }
}

/// `command`, run as `nobody`: as an agent that is not root runs it.
fn as_nobody(command: &Command) -> Command {
    let mut setpriv = Command::new("setpriv");
    setpriv.args(["--reuid=65534", "--regid=65534", "--clear-groups", "--"]);
    setpriv.arg(command.get_program()).args(command.get_args());
    setpriv
}

/// Leaves `runtime` offering its containers only what `nobody` can read of the server's tools and certificates, as an
/// agent running as its own user would find them: not a runtime or a certificate in root's home, as this machine's
/// `bun` and proxy's certificates are.
pub(crate) fn as_its_own_user(runtime: &mut RuncRuntime) {
    let reaches = |path: &Path| {
        as_nobody(Command::new("test").arg("-r").arg(path)).status().is_ok_and(|ended| ended.success())
    };
    runtime.host.tools.retain(|tool| reaches(tool));
    runtime.certificates.retain(|certificate| reaches(certificate));
}

/// What `nobody` gets from `runsc` called as the runtime calls it, with `args`.
fn runsc_as_nobody(runtime: &RuncRuntime, args: &[&str]) -> std::io::Result<std::process::Output> {
    let mut call = runtime.oci.command();
    call.args(args);
    as_nobody(&call).output()
}

/// The container a test started by its command, and its network, removed however the test ends: the runtime does not
/// know it, so would leave it, and its pasta, running.
struct Removed<'a> {
    runtime: &'a RuncRuntime,
    id: &'a str,
}

impl Drop for Removed<'_> {
    fn drop(&mut self) {
        drop(runsc_as_nobody(self.runtime, &["delete", "--force", self.id]));
        crate::network::disconnect(&self.runtime.bundle(self.id));
    }
}

#[test]
fn runs_the_app_inside_the_network_pasta_made_for_it_as_the_root_of_its_namespace_which_owns_its_build() {
    let fixture = as_agent_not_root(engine());
    let runtime = fixture.runtime();
    let build = build(&fixture, "rev_1");
    std::fs::write(build.join("probe.py"), PROBE).unwrap();
    // Something else the server keeps on its loopback.
    let private = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let elsewhere = format!("127.0.0.1:{}", private.local_addr().unwrap().port());
    let port = free_app_port();
    let own = format!("127.0.0.1:{port}");
    let command = format!("echo \"uid $(id -u)\" > written && exec python3 probe.py {elsewhere} {own}");
    let mut app = spec("prj_1.rev_1.web", &command, &build);
    app.env.push(("PORT".to_owned(), port.to_string()));
    let _removed = start_as_nobody(&fixture, &app, Some((port, port))).unwrap();
    // Started by its command, not by `start`, so read from its log as the runtime would.
    let output = || weft_os::output::read(&runtime.log(&app.id), 0).0;
    eventually(|| output().contains("done"));
    let output = output();
    assert_eq!(came_to(&output, &elsewhere).as_deref(), Some("refused"), "{output}");
    assert_eq!(came_to(&output, &own).as_deref(), Some("reached"), "its own port:\n{output}");
    assert!(answers(SocketAddr::from((Ipv4Addr::LOCALHOST, port))), "the router reaches it at its port");
    let written = build.join("written");
    assert_eq!(std::fs::read_to_string(&written).unwrap(), "uid 0\n", "the root of its namespace");
    assert_eq!(std::fs::metadata(&written).unwrap().uid(), NOBODY.0, "which is the agent's user");

    // What else the agent asks of runsc, it asks as its user, outside those namespaces.
    let listed = runsc_as_nobody(runtime, &["list", "--format", "json"]).unwrap();
    assert!(String::from_utf8_lossy(&listed.stdout).contains("\"running\""), "{listed:?}");
    let deleted = runsc_as_nobody(runtime, &["delete", "--force", &app.id]).unwrap();
    assert!(deleted.status.success(), "{deleted:?}");
    crate::network::disconnect(&runtime.bundle(&app.id));
    let listed = runsc_as_nobody(runtime, &["list", "--format", "json"]).unwrap();
    assert!(!String::from_utf8_lossy(&listed.stdout).contains(&app.id), "{listed:?}");
}

/// An app such an agent started before networks refused a cloud's metadata service (decision 0179) is refused it as
/// the next runtime takes it over: as the agent's user, which enters the network through pasta's user namespace.
#[test]
fn refuses_a_clouds_metadata_service_again_as_the_agents_user() {
    let fixture = as_agent_not_root(engine());
    let runtime = fixture.runtime();
    let build = build(&fixture, "rev_1");
    std::fs::write(build.join("ask.py"), ASK_AGAIN).unwrap();
    let app = spec("prj_1.rev_1.worker", "exec python3 ask.py", &build);
    let _removed = start_as_nobody(&fixture, &app, None).unwrap();
    let log = runtime.log(&app.id);
    let said = |since| weft_os::output::read(&log, since).0.lines().last().map(str::to_owned);
    eventually(|| said(0).as_deref() == Some("EACCES"));
    let kept = std::fs::read_to_string(runtime.bundle(&app.id).join("holder.pid")).unwrap();
    let holder = crate::procs::Proc::read(&kept).unwrap().pid;
    // As an earlier agent's network was: nothing refused.
    let flushed = Command::new("nsenter")
        .args(["--target", &holder.to_string(), "--net", "ip", "route", "flush", "type", "prohibit"])
        .status()
        .unwrap();
    assert!(flushed.success());
    let since = weft_os::output::read(&log, 0).1;
    eventually(|| said(since).is_some_and(|line| line != "EACCES"));
    let again = as_nobody(&crate::network::refusing_again(holder, false)).output().unwrap();
    assert!(again.status.success(), "{again:?}");
    let since = weft_os::output::read(&log, 0).1;
    eventually(|| said(since).as_deref() == Some("EACCES"));
}
