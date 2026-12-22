//! Laying the release out below `/var/lib/weft`, a folder the weft user owns: what stands there is whatever that user,
//! or an app that got hold of it, last put there, so root itself touches nothing in it.

use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::Path;
use std::process::{Command, Output};

use weft_testkit::TempDir;

use super::tests::{at, script};

/// Stands in for `runuser`, which only root may run: says how it was called and what it was called with, then runs
/// the command as whoever runs the test, unless `$ONLY_SAY` is set.
const RUNUSER: &str = "#!/bin/sh\nprintf '%s ' \"$@\" >> \"$SAID\"\nenv >> \"$SAID.env\"\nshift 3\n\
    [ -n \"$ONLY_SAY\" ] || exec \"$@\"\ncat > /dev/null\n";

/// Runs the install's releases section on `releases` with a release unpacked whose agent says `agent`; with
/// `as_weft` false, whatever it would do as the weft user is not done. What became of it, and how `runuser` was called.
fn lay_out(releases: &Path, agent: &str, as_weft: bool) -> (Output, String, String) {
    let (out, said, env, _) = lay_out_where(releases, agent, as_weft, "active", "");
    (out, said, env)
}

/// Stands in for `systemctl` on a server whose agent systemd says is what the file `$AGENT` holds.
const SYSTEMCTL: &str = "#!/bin/sh\ncase \"$1\" in\n\
    is-active) cat \"$AGENT\"; exec grep -qx active \"$AGENT\" ;;\n\
    stop) echo inactive > \"$AGENT\" ;;\n\
    start) echo active > \"$AGENT\" ;;\nesac\n";

/// [`lay_out`] on a server whose agent is as `was` says, followed by `then` of the install: how that agent is once it has
/// ended, too.
fn lay_out_where(
    releases: &Path,
    agent: &str,
    as_weft: bool,
    was: &str,
    then: &str,
) -> (Output, String, String, String) {
    let script = script();
    let section = &script[at(&script, "# releases: begin")..at(&script, "# releases: end")];
    let (unpacked, bin) = (TempDir::new("unpacked"), TempDir::new("runuser"));
    std::fs::write(unpacked.path().join("weft-agent"), agent).unwrap();
    std::fs::write(unpacked.path().join("weft-router"), "router").unwrap();
    let runuser = bin.path().join("runuser");
    // The section clears the environment before `runuser`, so what the stand-in needs is written into it.
    let said = bin.path().join("said");
    let settings = format!("SAID='{}'\nONLY_SAY={}\n", said.display(), if as_weft { "" } else { "1" });
    std::fs::write(&runuser, RUNUSER.replacen('\n', &format!("\n{settings}"), 1)).unwrap();
    let (systemctl, state) = (bin.path().join("systemctl"), bin.path().join("agent"));
    let state_is = format!("\nAGENT='{}'\n", state.display());
    std::fs::write(&systemctl, SYSTEMCTL.replacen('\n', &state_is, 1)).unwrap();
    std::fs::write(&state, format!("{was}\n")).unwrap();
    for program in [&runuser, &systemctl] {
        std::fs::set_permissions(program, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    let path = format!("{}:{}", bin.path().display(), std::env::var("PATH").unwrap_or_default());
    let out = Command::new("bash")
        .arg("-c")
        .arg(format!("set -euo pipefail\n{section}\n{then}"))
        .env("PATH", path)
        .env("WEFT_DATABASE_URL", "postgres://weft:a-password@127.0.0.1/weft")
        .env("releases", releases)
        .env("tmp", unpacked.path())
        .output()
        .unwrap();
    let read = |path: std::path::PathBuf| std::fs::read_to_string(path).unwrap_or_default();
    (out, read(said.clone()), read(said.with_extension("env")), read(state).trim().to_owned())
}

fn install_release(releases: &Path, agent: &str) {
    let (out, ..) = lay_out(releases, agent, true);
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
}

fn mode(path: &Path) -> u32 {
    std::fs::metadata(path).unwrap().permissions().mode() & 0o777
}

#[test]
fn never_follows_as_root_what_the_weft_user_put_in_its_own_folder() {
    let dir = TempDir::new("planted");
    // A folder of root's, with a file where the release would go, and the weft user's link to it.
    let (roots, releases) = (dir.path().join("etc"), dir.path().join("releases"));
    std::fs::create_dir_all(roots.join("0.1.0")).unwrap();
    std::fs::write(roots.join("0.1.0/kept"), "root's").unwrap();
    std::fs::set_permissions(&roots, std::fs::Permissions::from_mode(0o700)).unwrap();
    symlink(&roots, &releases).unwrap();
    let (out, said, _) = lay_out(&releases, "agent", false);
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    assert_eq!(mode(&roots), 0o700, "root changed what the link leads to");
    assert_eq!(std::fs::read_to_string(roots.join("0.1.0/kept")).unwrap(), "root's");
    let names: Vec<_> = std::fs::read_dir(&roots).unwrap().map(|e| e.unwrap().file_name()).collect();
    assert_eq!(names, ["0.1.0"], "root wrote where the link leads");
    assert_eq!(said, format!("-u weft -- bash -s -- {} ", releases.display()), "all of it as the weft user");
}

#[test]
fn hands_the_weft_user_nothing_of_roots_environment() {
    let dir = TempDir::new("releases");
    let (out, _, env) = lay_out(&dir.path().join("releases"), "agent", true);
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    assert!(env.contains("PATH="), "{env}");
    assert!(
        !env.contains("a-password"),
        "a process of the weft user's shows its environment to the rest: {env}"
    );
}

fn points(releases: &Path, link: &str) -> Option<String> {
    std::fs::read_link(releases.join(link)).ok().map(|p| p.display().to_string())
}

#[test]
fn lays_the_release_out_for_the_agent_to_move_keeping_the_one_before() {
    let dir = TempDir::new("releases");
    let releases = dir.path().join("releases");
    install_release(&releases, "agent 0.1.0");
    assert_eq!(points(&releases, "current").as_deref(), Some("0.1.0"));
    assert_eq!(points(&releases, "previous"), None, "a first install has nothing before it");
    let agent = releases.join("current/weft-agent");
    assert_eq!(std::fs::read_to_string(&agent).unwrap(), "agent 0.1.0");
    assert_eq!(std::fs::metadata(&agent).unwrap().permissions().mode() & 0o777, 0o755);

    // Over a release the agent had moved to, on trial, with a release it went back from.
    std::fs::create_dir(releases.join("0.0.9")).unwrap();
    std::os::unix::fs::symlink("0.0.9", releases.join(".link")).unwrap();
    std::fs::rename(releases.join(".link"), releases.join("current")).unwrap();
    std::fs::write(releases.join("trial"), "0.0.9\n1\n").unwrap();
    std::fs::write(releases.join("went-back"), "0.0.8\nit did not start\n").unwrap();
    install_release(&releases, "agent 0.1.0, again");
    assert_eq!(points(&releases, "current").as_deref(), Some("0.1.0"));
    assert_eq!(points(&releases, "previous").as_deref(), Some("0.0.9"));
    assert!(!releases.join("trial").exists() && !releases.join("went-back").exists(), "installed by hand");
    assert_eq!(std::fs::read_to_string(releases.join("0.1.0/weft-agent")).unwrap(), "agent 0.1.0, again");

    // The same release again keeps the one before it.
    install_release(&releases, "agent 0.1.0, once more");
    assert_eq!(points(&releases, "previous").as_deref(), Some("0.0.9"));
    assert_eq!(
        std::fs::read_to_string(releases.join("current/weft-agent")).unwrap(),
        "agent 0.1.0, once more"
    );
    let mut names: Vec<_> = std::fs::read_dir(&releases)
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    assert_eq!(names, ["0.0.9", "0.1.0", "current", "previous"], "nothing half-made is left");
}

/// A release that cannot be laid out (a full disk, a folder in the way) once left the server with its agent stopped:
/// nothing deployed there, woken or moved until someone installed it again.
#[test]
fn a_server_whose_agent_ran_runs_one_whatever_stops_the_install() {
    let dir = TempDir::new("releases-failed");
    let (in_the_way, fresh) = (dir.path().join("in-the-way"), dir.path().join("releases"));
    std::fs::write(&in_the_way, "not a folder").unwrap();
    // The firewall that would not load takes the agent that waits for it down with it.
    let firewall = "systemctl stop weft-agent\nfalse";
    for (releases, then) in [(&in_the_way, ""), (&fresh, firewall)] {
        for (was, runs) in [
            ("active", true),
            ("activating", true),
            // Stopped by its operator, or never installed.
            ("inactive", false),
            ("unknown", false),
        ] {
            let (out, _, _, now) = lay_out_where(releases, "agent", true, was, then);
            assert!(!out.status.success(), "the install still fails");
            assert_eq!(now == "active", runs, "its agent was {was} and is {now}, {then:?}");
        }
    }
    let (out, _, _, now) = lay_out_where(&fresh, "agent", true, "active", "");
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    assert_eq!(now, "active");
}
