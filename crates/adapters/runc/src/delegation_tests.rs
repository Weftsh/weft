//! Delegation on a real server: cgroup v2 under systemd 254 or later, as root, as CI's runners are. `cargo xtask`
//! leaves these out, loudly, where there is none (this cloud sandbox: cgroup v1, no systemd); CI fails without.
//!
//! A unit made as the install makes the agent's (`Delegate=`, `DelegateSubgroup=agent`, `KillMode=process`) runs
//! runc as `nobody` with a `config.json` this adapter wrote for an agent that is not root and was handed that
//! unit's cgroup: its container is held to its limits, a `runc update` as `nobody` changes them, and a restart of
//! the unit leaves the container running, still held, and the new main process in the agent's subgroup.

use std::os::unix::fs::PermissionsExt;
use std::process::{Child, Command};
use std::time::{Duration, Instant};

use weft_domain::{AppLimits, EnvTarget};
use weft_ports::ProcessSpec;
use weft_testkit::TempDir;

use super::*;
use crate::config::NOBODY;

fn read(path: &Path) -> String {
    std::fs::read_to_string(path).unwrap_or_default().trim().to_owned()
}

fn eventually(what: &str, mut condition: impl FnMut() -> bool) {
    let started = Instant::now();
    while !condition() {
        assert!(started.elapsed() < Duration::from_secs(20), "never happened: {what}");
        std::thread::sleep(Duration::from_millis(50));
    }
}

fn run(program: &str, args: &[&str]) -> String {
    let out = Command::new(program).args(args).output().unwrap();
    let said = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    assert!(out.status.success(), "{program} {args:?}: {said}");
    said.trim().to_owned()
}

/// A process left in a cgroup, killed when the test ends.
struct Sleeper(Child);

impl Drop for Sleeper {
    fn drop(&mut self) {
        drop(self.0.kill());
        drop(self.0.wait());
    }
}

#[test]
fn moves_what_runs_in_the_cgroup_into_the_agents_subgroup_and_gives_its_children_controllers() {
    let root = Path::new(ROOT);
    let tests = root.join("weft-tests");
    std::fs::create_dir_all(&tests).unwrap();
    std::fs::write(tests.join("cgroup.subtree_control"), "+cpu +memory +pids").unwrap();
    let base = format!("/weft-tests/claim-{}", std::process::id());
    let dir = folder(root, &base);
    std::fs::create_dir_all(&dir).unwrap();
    let sleeper = Sleeper(Command::new("sleep").arg("60").spawn().unwrap());
    let pid = sleeper.0.id();
    std::fs::write(dir.join("cgroup.procs"), pid.to_string()).unwrap();
    // Held there, the cgroup cannot give its children a controller: the kernel's rule `claim` works around.
    assert!(std::fs::write(dir.join("cgroup.subtree_control"), "+memory").is_err());

    claim(root, &base).unwrap();

    assert!(within(&format!("{base}/{SUBGROUP}"), pid), "{}", read(&dir.join("cgroup.procs")));
    assert_eq!(read(&dir.join("cgroup.procs")), "");
    let given = read(&dir.join("cgroup.subtree_control"));
    for controller in CONTROLLERS {
        assert!(given.split_whitespace().any(|c| c == controller), "{given}");
    }
    drop(sleeper);
    eventually("the sleeper's gone", || read(&dir.join(SUBGROUP).join("cgroup.procs")).is_empty());
    std::fs::remove_dir(dir.join(SUBGROUP)).unwrap();
    std::fs::remove_dir(&dir).unwrap();
}

/// The unit, its files and its container, gone when the test ends however it ends.
struct Unit {
    name: String,
    file: PathBuf,
    state: PathBuf,
    id: String,
}

impl Drop for Unit {
    fn drop(&mut self) {
        let state = self.state.to_string_lossy().into_owned();
        drop(Command::new("runc").args(["--root", &state, "delete", "--force", &self.id]).output());
        drop(Command::new("systemctl").args(["stop", &self.name]).output());
        drop(Command::new("systemctl").args(["kill", "--signal=KILL", &self.name]).output());
        drop(std::fs::remove_file(&self.file));
        drop(Command::new("systemctl").arg("daemon-reload").output());
        drop(Command::new("systemctl").args(["reset-failed", &self.name]).output());
    }
}

fn main_pid(unit: &str) -> u32 {
    run("systemctl", &["show", "--property=MainPID", "--value", unit]).parse().unwrap()
}

#[test]
fn holds_the_containers_of_an_agent_that_is_not_root_to_their_limits_in_the_cgroup_systemd_hands_it() {
    let name = format!("weft-test-delegation-{}.service", std::process::id());
    let base = format!("/system.slice/{name}");
    let dir = TempDir::new("delegation");
    let build = dir.path().join("build");
    std::fs::create_dir_all(&build).unwrap();
    std::fs::write(build.join("index.html"), "<h1>held</h1>\n").unwrap();
    let limits = AppLimits::for_environment(EnvTarget::Preview);
    let id = "prj_1.rev_1.web".to_owned();
    let spec = ProcessSpec {
        id: id.clone(),
        command: "exec sleep 600".to_owned(),
        build: build.clone(),
        dir: build.clone(),
        env: Vec::new(),
        limits,
        image: None,
    };

    // The bundle as an agent running as `nobody`, handed the unit's cgroup, writes it.
    let mut runtime = RuncRuntime::new(dir.path().join("run"), "/weft-tests/delegation").unwrap();
    runtime.host.root = false;
    (runtime.host.uid, runtime.host.gid) = NOBODY;
    runtime.host.open_files = Some(1024);
    runtime.cgroups = Ok(base.clone());
    runtime.prepare(&spec).unwrap();
    runtime.write_config(&spec, None).unwrap();
    for folder in [dir.path(), build.as_path()] {
        std::fs::set_permissions(folder, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    let run_dir = dir.path().join("run");
    run("chown", &["-R", "65534:65534", &run_dir.to_string_lossy()]);

    let state = run_dir.join("state");
    let unit = Unit {
        file: Path::new("/run/systemd/system").join(&name),
        name: name.clone(),
        state: state.clone(),
        id: id.clone(),
    };
    let start = format!(
        "runc --root {} run --detach --bundle {} {id} >>{} 2>&1; exec sleep infinity",
        state.display(),
        runtime.bundle(&id).display(),
        run_dir.join("unit.log").display()
    );
    let text = format!(
        "[Service]\nUser=nobody\nDelegate=cpu memory pids\nDelegateSubgroup={SUBGROUP}\nKillMode=process\n\
         ExecStartPre=/bin/true\nExecStart=/bin/sh -c '{start}'\n"
    );
    std::fs::write(&unit.file, text).unwrap();
    run("systemctl", &["daemon-reload"]);
    run("systemctl", &["start", &name]);

    let group = folder(Path::new(ROOT), &format!("{base}/{id}"));
    eventually("the container's cgroup", || !read(&group.join("cgroup.procs")).is_empty());
    let held = |limits: AppLimits| {
        assert_eq!(read(&group.join("memory.max")), (limits.memory_mb * 1024 * 1024).to_string());
        assert_eq!(read(&group.join("pids.max")), limits.pids.to_string());
        let quota = u64::from(limits.cpu_millis) * crate::config::PERIOD / 1000;
        assert_eq!(read(&group.join("cpu.max")), format!("{quota} {}", crate::config::PERIOD));
    };
    held(limits);
    // The agent's way in: its own cgroup is `<unit>/agent`, the unit's is its user's.
    let first = main_pid(&name);
    assert!(within(&format!("{base}/{SUBGROUP}"), first));
    let own = read(&PathBuf::from(format!("/proc/{first}/cgroup")));
    assert_eq!(super::base(Path::new(ROOT), &own, NOBODY.0), Ok(base.clone()));

    // Raised in place, by runc as the agent's user, as `limit` does.
    let raised = AppLimits::for_environment(EnvTarget::Production);
    let update: Vec<String> =
        ["--root".to_owned(), state.to_string_lossy().into_owned(), "update".to_owned()]
            .into_iter()
            .chain(crate::config::update_flags(raised, runtime.host.swap))
            .chain([id.clone()])
            .collect();
    let mut setpriv = vec!["--reuid=65534", "--regid=65534", "--clear-groups", "runc"];
    setpriv.extend(update.iter().map(String::as_str));
    run("setpriv", &setpriv);
    held(raised);

    // Restarted, the agent comes back in its subgroup; its container runs on, held as it was.
    run("systemctl", &["restart", &name]);
    eventually("the unit's back", || main_pid(&name) != first && main_pid(&name) != 0);
    assert!(within(&format!("{base}/{SUBGROUP}"), main_pid(&name)));
    let status = run("runc", &["--root", &state.to_string_lossy(), "state", &id]);
    assert!(status.contains("\"running\""), "{status}");
    held(raised);
    drop(unit);
}
