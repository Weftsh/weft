//! Delegation on a real server: cgroup v2 under systemd 254 or later, as root, as CI's runners are. `cargo xtask`
//! leaves these out, loudly, where there is none (this cloud sandbox: cgroup v1, no systemd); CI fails without.
//!
//! A unit made as the install makes the agent's (`Delegate=`, `DelegateSubgroup=agent`, `KillMode=process`) runs
//! runc as `nobody` with a `config.json` this adapter wrote for an agent that is not root and was handed that
//! unit's cgroup: its container is held to its limits, a `runc update` as `nobody` changes them, and a restart of
//! the unit leaves the container running, with the new main process in the agent's subgroup, held again to the
//! limits it last had once the agent takes it over.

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
    eventually_or(what, &mut condition, String::new);
}

/// As `eventually`, saying what `diagnose` finds when it never happens.
fn eventually_or(what: &str, condition: &mut dyn FnMut() -> bool, diagnose: impl Fn() -> String) {
    let started = Instant::now();
    while !condition() {
        assert!(started.elapsed() < Duration::from_secs(20), "never happened: {what}\n{}", diagnose());
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// What runc, systemd and the cgroups say, for a failure to show.
fn diagnosis(name: &str, base: &str, id: &str, state: &Path, log: &Path) -> String {
    let said = |program: &str, args: &[&str]| {
        Command::new(program).args(args).output().map_or_else(
            |e| format!("{program}: {e}"),
            |out| format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr)),
        )
    };
    let dir = folder(Path::new(ROOT), base);
    let files = ["cgroup.controllers", "cgroup.subtree_control", "cgroup.procs"]
        .iter()
        .map(|file| format!("{base}/{file}: {:?}", read(&dir.join(file))))
        .collect::<Vec<_>>()
        .join("\n");
    let mut children: Vec<String> = std::fs::read_dir(&dir)
        .map(|entries| {
            entries
                .flatten()
                .filter(|e| e.path().is_dir())
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .collect()
        })
        .unwrap_or_default();
    children.sort();
    format!(
        "runc's output: {:?}\n{files}\nits cgroups: {children:?}\n{id}'s controllers: {:?}\nrunc state: {}\n{}",
        read(log),
        read(&dir.join(id).join("cgroup.controllers")),
        said("runc", &["--root", &state.to_string_lossy(), "state", id]),
        said("systemctl", &["status", "--no-pager", "--full", name]),
    )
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

/// The unit, its files and its container (removed by `delete`, a program and its arguments), gone when the test ends
/// however it ends.
struct Unit {
    name: String,
    file: PathBuf,
    delete: Vec<String>,
}

impl Drop for Unit {
    fn drop(&mut self) {
        if let Some((program, args)) = self.delete.split_first() {
            drop(Command::new(program).args(args).output());
        }
        drop(Command::new("systemctl").args(["stop", &self.name]).output());
        drop(Command::new("systemctl").args(["kill", "--signal=KILL", &self.name]).output());
        drop(std::fs::remove_file(&self.file));
        drop(Command::new("systemctl").arg("daemon-reload").output());
        drop(Command::new("systemctl").args(["reset-failed", &self.name]).output());
    }
}

/// `runc update` of the container `id` to `limits`, as `nobody`: as the agent's user runs it.
fn as_nobody_update(state: &Path, id: &str, limits: AppLimits, swap: bool) {
    let update: Vec<String> =
        ["--root".to_owned(), state.to_string_lossy().into_owned(), "update".to_owned()]
            .into_iter()
            .chain(crate::config::update_flags(limits, swap))
            .chain([id.to_owned()])
            .collect();
    let mut setpriv = vec!["--reuid=65534", "--regid=65534", "--clear-groups", "runc"];
    setpriv.extend(update.iter().map(String::as_str));
    run("setpriv", &setpriv);
}

/// What runc says of the container `id`, or nothing.
fn run_state(state: &Path, id: &str) -> String {
    let out = Command::new("runc").args(["--root", &state.to_string_lossy(), "state", id]).output();
    out.map(|out| String::from_utf8_lossy(&out.stdout).into_owned()).unwrap_or_default()
}

fn main_pid(unit: &str) -> u32 {
    run("systemctl", &["show", "--property=MainPID", "--value", unit]).parse().unwrap()
}

/// `words` as one line of `sh`, each quoted.
fn shell<S: AsRef<str>>(words: &[S]) -> String {
    words
        .iter()
        .map(|word| format!("'{}'", word.as_ref().replace('\'', "'\\''")))
        .collect::<Vec<_>>()
        .join(" ")
}

/// Starts a unit made as the install makes the agent's, whose main process, as the agent does once it is handed
/// its cgroup (`claim`), turns on the controllers for the cgroups made in it, then runs `started` (a program and its
/// arguments: the engine running a container) as the agent's `nobody`, from a script beside `log` (systemd would read
/// the command's quotes and `$` itself).
fn start(name: &str, base: &str, started: &[String], log: &Path, delete: Vec<String>) -> Unit {
    let unit = Unit { file: Path::new("/run/systemd/system").join(name), name: name.to_owned(), delete };
    let controls = folder(Path::new(ROOT), base).join("cgroup.subtree_control");
    let log_word = shell(&[log.to_string_lossy()]);
    let script = log.with_file_name("unit.sh");
    let text = format!(
        "echo +cpu +memory +pids >{controls} 2>>{log_word}\n{started} >>{log_word} 2>&1\nexec sleep infinity\n",
        controls = shell(&[controls.to_string_lossy()]),
        started = shell(started),
    );
    std::fs::write(&script, text).unwrap();
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
    let text = format!(
        "[Service]\nUser=nobody\nDelegate=cpu memory pids\nDelegateSubgroup={SUBGROUP}\nKillMode=process\n\
         ExecStartPre=/bin/true\nExecStart=/bin/sh {}\n",
        script.display()
    );
    std::fs::write(&unit.file, text).unwrap();
    run("systemctl", &["daemon-reload"]);
    run("systemctl", &["start", name]);
    unit
}

/// A container's network, ended however the test ends.
struct Network(PathBuf);

impl Drop for Network {
    fn drop(&mut self) {
        crate::network::disconnect(&self.0);
    }
}

/// A preview that sleeps, its build in `dir`.
fn sleeping(dir: &Path) -> ProcessSpec {
    let build = dir.join("build");
    std::fs::create_dir_all(&build).unwrap();
    std::fs::write(build.join("index.html"), "<h1>held</h1>\n").unwrap();
    ProcessSpec {
        id: "prj_1.rev_1.web".to_owned(),
        command: "exec sleep 600".to_owned(),
        build: build.clone(),
        dir: build,
        env: Vec::new(),
        limits: AppLimits::for_environment(EnvTarget::Preview),
        image: None,
        toolchain: Vec::new(),
        calls: None,
        service: None,
    }
}

/// What a cgroup holding the container to `limits` has in its files.
fn held_by(limits: AppLimits) -> [(&'static str, String); 3] {
    let quota = u64::from(limits.cpu_millis) * crate::config::PERIOD / 1000;
    [
        ("memory.max", (limits.memory_mb * 1024 * 1024).to_string()),
        ("pids.max", limits.pids.to_string()),
        ("cpu.max", format!("{quota} {}", crate::config::PERIOD)),
    ]
}

#[test]
fn holds_the_containers_of_an_agent_that_is_not_root_to_their_limits_in_the_cgroup_systemd_hands_it() {
    let name = format!("weft-test-delegation-{}.service", std::process::id());
    let base = format!("/system.slice/{name}");
    let dir = TempDir::new("delegation");
    let spec = sleeping(dir.path());
    let (id, build, limits) = (spec.id.clone(), spec.build.clone(), spec.limits);

    // The bundle as an agent running as `nobody`, handed the unit's cgroup, writes it.
    let mut runtime = RuncRuntime::new(dir.path().join("run"), "/weft-tests/delegation").unwrap();
    runtime.host.root = false;
    (runtime.host.uid, runtime.host.gid) = NOBODY;
    runtime.host.open_files = Some(1024);
    runtime.cgroups = Ok(base.clone());
    runtime.prepare(&spec).unwrap();
    // Its network, made as the agent makes one: pasta as the agent's `nobody`, whose user namespace it joins.
    let made = crate::isolation::connect(&runtime.bundle(&id), NOBODY, (true, false), &Default::default());
    let _network = Network(runtime.bundle(&id));
    let joined = crate::isolation::Joined { joins: crate::isolation::Joins::WithUser, ..made.unwrap() };
    runtime.write_config(&spec, Some(&joined)).unwrap();
    for folder in [dir.path(), build.as_path()] {
        std::fs::set_permissions(folder, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    let run_dir = dir.path().join("run");
    run("chown", &["-R", "65534:65534", &run_dir.to_string_lossy()]);

    let state = run_dir.join("state");
    let log = run_dir.join("unit.log");
    let runc = |args: &[&str]| -> Vec<String> {
        ["runc", "--root", &state.to_string_lossy()].iter().chain(args).map(|w| (*w).to_owned()).collect()
    };
    let bundle = runtime.bundle(&id).to_string_lossy().into_owned();
    let started = runc(&["run", "--detach", "--bundle", &bundle, &id]);
    let unit = start(&name, &base, &started, &log, runc(&["delete", "--force", &id]));

    let group = folder(Path::new(ROOT), &format!("{base}/{id}"));
    let diagnose = || diagnosis(&name, &base, &id, &state, &log);
    let running = || run_state(&state, &id).contains("\"running\"");
    eventually_or("the container runs", &mut || running(), diagnose);
    let held = |limits: AppLimits| {
        for (file, value) in held_by(limits) {
            assert_eq!(read(&group.join(file)), value, "{file}\n{}", diagnose());
        }
    };
    held(limits);
    // The agent's way in: its own cgroup is `<unit>/agent`, the unit's is its user's.
    let first = main_pid(&name);
    assert!(within(&format!("{base}/{SUBGROUP}"), first), "{}", diagnose());
    let own = read(&PathBuf::from(format!("/proc/{first}/cgroup")));
    assert_eq!(super::base(Path::new(ROOT), &own, NOBODY.0), Ok(base.clone()));

    // Raised in place, by runc as the agent's user, and kept, as `limit` does.
    let raised = AppLimits::for_environment(EnvTarget::Production);
    as_nobody_update(&state, &id, raised, runtime.host.swap);
    crate::held_to::remember(&runtime, &id, raised).unwrap();
    held(raised);

    // Restarted, the agent comes back in its subgroup, and its container runs on; but systemd turns the unit's
    // controllers off and on again as it restarts it, which leaves the container held to nothing (as CI's runner's
    // does), until the agent takes it over and holds it to what it last held it to, as `held_to::restore` does.
    run("systemctl", &["restart", &name]);
    eventually("the unit's back", || main_pid(&name) != first && main_pid(&name) != 0);
    assert!(within(&format!("{base}/{SUBGROUP}"), main_pid(&name)), "{}", diagnose());
    assert!(running(), "{}", diagnose());
    let kept = crate::held_to::remembered(&runtime, &id).unwrap();
    as_nobody_update(&state, &id, kept, runtime.host.swap);
    held(raised);
    drop(unit);
}

#[path = "delegation_gvisor_tests.rs"]
mod with_runsc;
