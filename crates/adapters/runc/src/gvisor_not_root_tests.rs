//! gVisor under an agent that is not root, as an installed server's agent is (decisions 0047, 0107): runsc is started
//! inside the namespaces pasta made for the container, as the agent's own user. These tests run as root, so, as the
//! delegation tests do, the adapter writes the bundle and the command that runs its engine, and the test runs that
//! command as `nobody`, the agent's user here, whose pasta made the network.

use std::fs::File;
use std::net::{Ipv4Addr, SocketAddr, TcpListener};
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::Path;
use std::process::Command;

use super::{Explained, engine, fixture_with};
use crate::RuncRuntime;
use crate::config::NOBODY;
use crate::isolation::{Forwards, Joined, Joins, connect};
use crate::network::attacks::{PROBE, answers, came_to, free_app_port};
use crate::runtime::tests::{build, eventually, spec};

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
    let engine = engine();
    let fixture = Explained(fixture_with(|dir, cgroups| {
        let mut runtime = RuncRuntime::with_engine(dir, cgroups, engine)?;
        runtime.host.root = false;
        (runtime.host.uid, runtime.host.gid) = NOBODY;
        runtime.oci.rootless = true;
        // As an agent that systemd handed no cgroup: its containers are held to no limits (the delegation tests hold
        // them where it is handed one).
        runtime.cgroups = Err("handed no cgroup".to_owned());
        as_its_own_user(&mut runtime);
        Ok(runtime)
    }));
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
    runtime.prepare(&app).unwrap();
    // Its network, as such an agent makes one: pasta as the agent's user, runsc started inside it.
    let forwards = Forwards { inward: Some((port, port)), outward: Vec::new(), caller: None };
    let made = connect(&runtime.bundle(&app.id), NOBODY, (true, true), &forwards).unwrap();
    let _removed = Removed { runtime, id: &app.id };
    let joined = Joined { joins: Joins::StartedInside, ..made };
    runtime.write_config(&app, Some(&joined)).unwrap();
    // Everything the agent keeps is its user's, as an installed agent's is.
    std::fs::set_permissions(fixture.dir.path(), std::fs::Permissions::from_mode(0o755)).unwrap();
    let chown = Command::new("chown").arg("-R").arg("65534:65534").arg(fixture.dir.path()).status().unwrap();
    assert!(chown.success());

    let log = File::options().append(true).open(runtime.log(&app.id)).unwrap();
    let mut run = as_nobody(&runtime.run_command(&app, Some(&joined)));
    let ran = run.stdout(log.try_clone().unwrap()).stderr(log).status().unwrap();
    assert!(ran.success(), "{}", crate::log::tail(&runtime.log(&app.id)));
    // Started by its command, not by `start`, so read from its log as the runtime would.
    let output = || crate::log::read(&runtime.log(&app.id), 0).0;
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
