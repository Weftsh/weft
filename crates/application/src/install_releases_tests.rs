//! Laying the release out below `/var/lib/weft`, a folder the weft user owns: what stands there is whatever that user,
//! or an app that got hold of it, last put there, so root itself touches nothing in it.

use std::os::unix::fs::{MetadataExt, PermissionsExt, symlink};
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
    std::fs::set_permissions(&runuser, std::fs::Permissions::from_mode(0o755)).unwrap();
    let path = format!("{}:{}", bin.path().display(), std::env::var("PATH").unwrap_or_default());
    let out = Command::new("bash")
        .env("LC_ALL", "C")
        .arg("-c")
        .arg(format!("set -euo pipefail\n{section}"))
        .env("PATH", path)
        .env("WEFT_DATABASE_URL", "postgres://weft:a-password@127.0.0.1/weft")
        .env("releases", releases)
        .env("tmp", unpacked.path())
        .output()
        .unwrap();
    let read = |path: std::path::PathBuf| std::fs::read_to_string(path).unwrap_or_default();
    (out, read(said.clone()), read(said.with_extension("env")))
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

fn inode(path: &Path) -> u64 {
    std::fs::symlink_metadata(path).unwrap().ino()
}

/// The agent takes the release the control plane names while an install of it is still fetching packages, and the router
/// follows at once: replaced, that router's program is a removed one, which the wait for it never finds.
#[test]
fn leaves_a_release_that_is_there_already_as_it_is_for_the_router_that_runs_it() {
    let dir = TempDir::new("releases");
    let releases = dir.path().join("releases");
    install_release(&releases, "agent 0.1.0");
    let router = releases.join("0.1.0/weft-router");
    let was = inode(&router);
    symlink("0.0.9", releases.join(".link")).unwrap();
    std::fs::rename(releases.join(".link"), releases.join("current")).unwrap();
    install_release(&releases, "agent 0.1.0");
    assert_eq!(inode(&router), was, "the program the router runs was replaced by its like");
    assert_eq!(points(&releases, "current").as_deref(), Some("0.1.0"), "and it is the one installed");
    assert_eq!(points(&releases, "previous").as_deref(), Some("0.0.9"));
    assert!(!releases.join(".0.1.0.partial").exists(), "nothing half-made is left");
}

#[test]
fn replaces_a_release_that_is_not_whole_or_only_a_link() {
    let dir = TempDir::new("releases");
    let releases = dir.path().join("releases");
    install_release(&releases, "agent 0.1.0");
    let router = releases.join("0.1.0/weft-router");
    std::fs::set_permissions(&router, std::fs::Permissions::from_mode(0o644)).unwrap();
    install_release(&releases, "agent 0.1.0");
    assert_eq!(mode(&router), 0o755, "one that cannot start is put right");

    std::fs::remove_file(&router).unwrap();
    install_release(&releases, "agent 0.1.0");
    assert_eq!(std::fs::read_to_string(&router).unwrap(), "router");

    std::fs::remove_file(&router).unwrap();
    assert!(
        std::process::Command::new("mkfifo").args(["-m", "755"]).arg(&router).status().unwrap().success()
    );
    install_release(&releases, "agent 0.1.0");
    assert_eq!(
        std::fs::read_to_string(&router).unwrap(),
        "router",
        "never waits for a pipe to say something"
    );

    std::fs::rename(releases.join("0.1.0"), releases.join("elsewhere")).unwrap();
    symlink("elsewhere", releases.join("0.1.0")).unwrap();
    install_release(&releases, "agent 0.1.0");
    let kind = std::fs::symlink_metadata(releases.join("0.1.0")).unwrap().file_type();
    assert!(kind.is_dir(), "the release's own folder, never a link's");
}
