use std::io::ErrorKind;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use weft_domain::ServerId;
use weft_testkit::TempDir;

use crate::install::{InstallSettings, install_script};

static ROUTER_STAGING: AtomicU64 = AtomicU64::new(0);

fn script() -> String {
    let server = ServerId::parse("srv_abc").unwrap();
    let settings = InstallSettings {
        server: &server,
        control_plane: "https://cp.example.com",
        agent_token: "a-token-of-at-least-thirty-two-chars",
        releases: "https://example.com/releases",
        version: "0.2.0",
        release_key: None,
        locked_down: false,
    };
    install_script(&settings).unwrap()
}

fn at(script: &str, needle: &str) -> usize {
    script.find(needle).unwrap_or_else(|| panic!("no {needle:?} in the script"))
}

/// A process whose program is `<releases>/<version>/weft-router` as the kernel names it, until it is dropped.
struct Router(Child);

impl Router {
    fn of(releases: &Path, version: &str) -> Self {
        let folder = releases.join(version);
        std::fs::create_dir_all(&folder).unwrap();
        let program = folder.join("weft-router");
        // Stage then rename: copying onto a path still held by a running router of the same release
        // (`reinstall_over("0.2.0")`) fails with ETXTBSY ("Text file busy"). Unlink the name first so
        // the running process keeps its inode; rename installs the new program beside it.
        let n = ROUTER_STAGING.fetch_add(1, Ordering::Relaxed);
        let staging = folder.join(format!("weft-router.staging.{n}"));
        std::fs::copy("/bin/bash", &staging).unwrap();
        let _ = std::fs::remove_file(&program);
        std::fs::rename(&staging, &program).unwrap();
        // Waits on its input, which stays open until the router is dropped. Under parallel load this
        // filesystem sometimes returns ETXTBSY on the first exec of a freshly written program; retry.
        let child = spawn_router(&program);
        Self(child)
    }
}

/// How long a program may stay busy: another thread's child holds its file open for writing from its fork to its exec,
/// which a busy machine may put off.
const BUSY_FOR_AT_MOST: Duration = Duration::from_secs(60);

fn spawn_router(program: &Path) -> Child {
    let deadline = Instant::now() + BUSY_FOR_AT_MOST;
    loop {
        let last = Instant::now() >= deadline;
        match Command::new(program).args(["-c", "read -r _"]).stdin(Stdio::piped()).spawn() {
            Ok(child) => return child,
            Err(err) if err.kind() == ErrorKind::ExecutableFileBusy => {
                assert!(!last, "spawn {}: after {BUSY_FOR_AT_MOST:?} still {err}", program.display());
                thread::sleep(Duration::from_millis(10));
            }
            Err(err) => panic!("spawn {}: {err}", program.display()),
        }
    }
}

impl Drop for Router {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// systemctl as the section asks it: whether the router is active (`active` in the folder), and its main process,
/// the old release's router until it has been asked `moves-at` times, then the new one's. Every call is written down.
const SYSTEMCTL: &str = r#"#!/bin/sh
echo "$*" >> "$WEFT_TEST/calls"
case "$*" in
  "is-active --quiet weft-router") [ -e "$WEFT_TEST/active" ] ;;
  "show -p MainPID --value weft-router")
    n=$(( $(cat "$WEFT_TEST/asked" 2>/dev/null || echo 0) + 1 ))
    echo "$n" > "$WEFT_TEST/asked"
    if [ "$n" -ge "$(cat "$WEFT_TEST/moves-at")" ]; then cat "$WEFT_TEST/new"; else cat "$WEFT_TEST/old"; fi ;;
esac
"#;

struct Reinstalled {
    calls: Vec<String>,
    said: String,
}

impl Reinstalled {
    fn restarted_the_router(&self) -> bool {
        self.calls.iter().any(|call| call == "restart weft-router")
    }

    fn asked_for_its_process(&self) -> usize {
        self.calls.iter().filter(|call| *call == "show -p MainPID --value weft-router").count()
    }
}

/// Runs the install's router section on a server moving from 0.1.0 to 0.2.0, where the router's unit as systemd
/// loaded it lets it hand over or not (`follows`), it runs or not, and it moves once asked `moves_at` times.
fn reinstall(follows: &str, active: bool, moves_at: u32) -> Reinstalled {
    reinstall_over("0.1.0", follows, active, moves_at)
}

/// As `reinstall`, with the router serving from release `was`.
fn reinstall_over(was: &str, follows: &str, active: bool, moves_at: u32) -> Reinstalled {
    let script = script();
    let section = &script[at(&script, "# router: begin")..at(&script, "# router: end")];
    let dir = TempDir::new("router");
    let releases = dir.path().join("releases");
    let (old, new) = (Router::of(&releases, was), Router::of(&releases, "0.2.0"));
    std::os::unix::fs::symlink("0.2.0", releases.join("current")).unwrap();
    let test = dir.path();
    std::fs::write(test.join("old"), old.0.id().to_string()).unwrap();
    std::fs::write(test.join("new"), new.0.id().to_string()).unwrap();
    std::fs::write(test.join("moves-at"), moves_at.to_string()).unwrap();
    if active {
        std::fs::write(test.join("active"), "").unwrap();
    }
    let bin = test.join("bin");
    std::fs::create_dir(&bin).unwrap();
    std::fs::write(bin.join("systemctl"), SYSTEMCTL).unwrap();
    std::fs::set_permissions(bin.join("systemctl"), std::fs::Permissions::from_mode(0o755)).unwrap();
    let path = format!("{}:{}", bin.display(), std::env::var("PATH").unwrap_or_default());
    let out = Command::new("bash")
        .env("LC_ALL", "C")
        // The wait takes no time here.
        .args(["-c", &format!("set -euo pipefail\nsleep() {{ :; }}\n{section}")])
        .env("PATH", path)
        .env("WEFT_TEST", test)
        .env("releases", &releases)
        .env("router_follows", follows)
        .output()
        .unwrap();
    let said = String::from_utf8_lossy(&out.stderr).into_owned();
    assert!(out.status.success(), "{said}");
    let calls = std::fs::read_to_string(test.join("calls")).unwrap_or_default();
    Reinstalled { calls: calls.lines().map(str::to_owned).collect(), said }
}

#[test]
fn leaves_a_serving_router_to_hand_over_to_the_new_release_by_itself() {
    let reinstalled = reinstall("all", true, 3);
    assert!(!reinstalled.restarted_the_router(), "{:?}", reinstalled.calls);
    assert_eq!(reinstalled.asked_for_its_process(), 3, "until 0.2.0's router is the service's main process");
}

#[test]
fn leaves_a_router_already_on_the_release_serving() {
    let reinstalled = reinstall("all", true, 1);
    assert!(!reinstalled.restarted_the_router(), "{:?}", reinstalled.calls);
    assert_eq!(reinstalled.asked_for_its_process(), 1);
}

#[test]
fn restarts_at_once_a_router_whose_program_was_replaced_by_another_of_its_release() {
    // A router looks for a release of another name (`successor` in the router's `handover.rs`), so this one never moves.
    let reinstalled = reinstall_over("0.2.0", "all", true, 1000);
    assert!(reinstalled.restarted_the_router(), "{:?}", reinstalled.calls);
    assert_eq!(reinstalled.asked_for_its_process(), 1, "no wait for a move that never comes");
    assert!(reinstalled.said.contains("runs a program of 0.2.0 that is replaced"), "{}", reinstalled.said);
}

#[test]
fn restarts_a_router_that_has_not_moved_within_200_seconds() {
    let reinstalled = reinstall("all", true, 1000);
    assert!(reinstalled.restarted_the_router(), "{:?}", reinstalled.calls);
    assert_eq!(reinstalled.asked_for_its_process(), 200);
    assert!(
        reinstalled.said.contains("did not move to 0.2.0 by itself within 200 s"),
        "{}",
        reinstalled.said
    );
}

#[test]
fn restarts_a_router_whose_unit_does_not_let_it_hand_over() {
    let reinstalled = reinstall("none", true, 1);
    assert!(reinstalled.restarted_the_router(), "{:?}", reinstalled.calls);
    assert_eq!(reinstalled.asked_for_its_process(), 0, "it would never move: no wait");
}

#[test]
fn starts_a_router_that_is_not_running() {
    let reinstalled = reinstall("all", false, 1);
    assert!(reinstalled.restarted_the_router(), "{:?}", reinstalled.calls);
    assert_eq!(reinstalled.asked_for_its_process(), 0);
}

#[test]
fn reads_whether_the_router_may_hand_over_from_its_unit_as_loaded_and_restarts_everything_else() {
    let script = script();
    let follows = at(&script, "router_follows=\"$(systemctl show -p NotifyAccess --value weft-router");
    let reload = at(&script, "systemctl daemon-reload\nsystemctl enable weft-firewall");
    assert!(follows < reload, "before systemd reads the unit just written");
    assert!(script.contains("systemctl restart weft-firewall weft-runtime weft-agent weft-edge.path\n"));
    assert!(at(&script, "systemctl restart weft-firewall") < at(&script, "# router: begin"));
    assert!(at(&script, "# router: end") < at(&script, "systemctl start weft-edge.service"));
    assert!(!script.contains("{router}"));
}

/// A program of a release's that a server runs as a service may stay behind when the server moves to the next one: one
/// that nobody hears the release of reads as updated. A new one is listed here once its release is said.
#[test]
fn every_program_of_a_release_that_a_server_runs_says_its_release_to_the_control_plane() {
    let script = script();
    let runs: Vec<&str> = script
        .lines()
        .filter_map(|line| Some(line.strip_prefix("ExecStart=")?.rsplit_once("/current/")?.1))
        .collect();
    let said = [
        ("weft-agent", "AgentHello.version"),
        ("weft-router", "AgentHello.router_version, from the router's load report"),
        ("weft-agent runtime", "HygienePayload.runtime_version"),
    ];
    for program in &runs {
        assert!(
            said.iter().any(|(name, _)| name == program),
            "nobody hears which release {program} is: {runs:?}"
        );
    }
    assert_eq!(runs.len(), said.len(), "{runs:?}");
}
