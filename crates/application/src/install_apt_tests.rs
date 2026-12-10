//! The install script fetches the archive's indexes again while a mirror is part way through a sync, as Ubuntu's
//! security archive was on 9 December 2026 ("File has unexpected size ... Mirror sync in progress?"), rather than stop
//! the install on the first miss.

use std::os::unix::fs::PermissionsExt;
use std::process::Command;

use weft_testkit::TempDir;

use super::tests::{at, script};

/// What running the script's `archive_indexes` did, with an `apt-get` whose first `failures` updates fail as a
/// mirror mid-sync makes them fail, and a `sleep` that only notes how long it was asked to wait.
struct Fetched {
    succeeded: bool,
    updates: usize,
    waits: Vec<String>,
    said: String,
}

fn fetch_indexes(failures: usize) -> Fetched {
    let script = script();
    let function = &script[at(&script, "# apt: begin")..at(&script, "# apt: end")];
    let dir = TempDir::new("install-apt");
    let programs = [
        (
            "apt-get",
            "#!/bin/sh\n[ \"$1\" = update ] || exit 2\necho update >> \"$NOTES/updates\"\n\
             [ \"$(wc -l < \"$NOTES/updates\")\" -gt \"$FAILURES\" ] && exit 0\n\
             echo 'E: Failed to fetch http://security.ubuntu.com/ubuntu/dists/resolute-security/main/binary-arm64/\
             Packages.xz  File has unexpected size (879460 != 879484). Mirror sync in progress?' >&2\nexit 100\n",
        ),
        ("sleep", "#!/bin/sh\necho \"$1\" >> \"$NOTES/waits\"\n"),
    ];
    for (name, body) in programs {
        let path = dir.path().join(name);
        std::fs::write(&path, body).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    let path = format!("{}:{}", dir.path().display(), std::env::var("PATH").unwrap_or_default());
    let out = Command::new("bash")
        .arg("-c")
        .arg(format!("set -euo pipefail\n{function}\narchive_indexes"))
        .env("PATH", path)
        .env("NOTES", dir.path())
        .env("FAILURES", failures.to_string())
        .output()
        .unwrap();
    let read = |name: &str| std::fs::read_to_string(dir.path().join(name)).unwrap_or_default();
    Fetched {
        succeeded: out.status.success(),
        updates: read("updates").lines().count(),
        waits: read("waits").lines().map(str::to_owned).collect(),
        said: String::from_utf8_lossy(&out.stderr).into_owned(),
    }
}

#[test]
fn fetches_the_archives_indexes_once_when_the_mirror_is_whole() {
    let fetched = fetch_indexes(0);
    assert!(fetched.succeeded, "{}", fetched.said);
    assert_eq!((fetched.updates, fetched.waits.len()), (1, 0));
    assert_eq!(fetched.said, "");
}

#[test]
fn fetches_the_archives_indexes_again_while_a_mirror_is_part_way_through_a_sync() {
    let fetched = fetch_indexes(2);
    assert!(fetched.succeeded, "{}", fetched.said);
    assert_eq!(fetched.updates, 3);
    assert_eq!(fetched.waits, ["10", "20"], "a little longer each time");
    assert!(fetched.said.contains("Mirror sync in progress?"), "apt's own words are shown: {}", fetched.said);
    assert!(fetched.said.contains("fetched again in 10 s"), "{}", fetched.said);
}

#[test]
fn stops_the_install_with_apts_words_when_the_indexes_never_download() {
    let fetched = fetch_indexes(usize::MAX);
    assert!(!fetched.succeeded, "the install stops");
    assert_eq!(fetched.updates, 5);
    assert_eq!(fetched.waits, ["10", "20", "40", "60"], "two minutes and ten seconds in all, then no more");
    assert!(fetched.said.contains("did not download after 5 tries"), "{}", fetched.said);
}

#[test]
fn fetches_the_indexes_through_the_retrying_function_before_installing_anything() {
    let script = script();
    let body = &script[at(&script, "# apt: end")..];
    let fetched = at(body, "archive_indexes\n");
    assert!(fetched < at(body, "apt-get install"), "the indexes come first");
    // CRIU's PPA, on Ubuntu 24.04, has its own indexes fetched once, apart (decision 0168): a server that cannot
    // reach it goes on without CRIU (`install_criu_tests.rs`).
    let ppa = at(body, "# criu: begin")..at(body, "# criu: end");
    let outside = format!("{}{}", &body[..ppa.start], &body[ppa.end..]);
    assert!(!outside.contains("apt-get update"), "nothing fetches the archive's without trying again");
}

/// What the script's package step did on `system` (its os-release, `ID:VERSION_CODENAME`) with an archive whose
/// `apt-cache policy criu` says `policy`, and which has CRIU's PPA's once their indexes are in: each `apt-get` run,
/// with the two settings it was given that change what apt does, and what the step said. The step's apt folder and
/// os-release are the test's own, never the machine's.
struct Installed {
    runs: Vec<String>,
    said: String,
}

fn install_packages(system: (&str, &str), policy: &str) -> Installed {
    let script = script();
    let function = &script[at(&script, "# apt: begin")..at(&script, "# apt: end")];
    let dir = TempDir::new("install-packages");
    let (apt, os_release) = (dir.path().join("apt"), dir.path().join("os-release"));
    std::fs::write(&os_release, format!("ID={}\nVERSION_CODENAME={}\n", system.0, system.1)).unwrap();
    let step = script[at(&script, "# needrestart")..at(&script, "tmp=\"$(mktemp -d)\"")]
        .replace("criu_package /etc/apt ", &format!("criu_package {} ", apt.display()))
        .replace("/etc/os-release", &os_release.display().to_string());
    assert!(
        step.contains(&format!("criu_package {} ", apt.display()))
            && !step.contains("/etc/apt")
            && !step.contains("/etc/os-release"),
        "the step is the test's own, never the machine's: {step}"
    );
    let programs = [
        (
            "apt-get",
            "#!/bin/sh\necho \"$* | DEBIAN_FRONTEND=${DEBIAN_FRONTEND:-} NEEDRESTART_SUSPEND=${NEEDRESTART_SUSPEND:-}\" \
             >> \"$NOTES/runs\"\n",
        ),
        (
            "apt-cache",
            "#!/bin/sh\n[ \"$*\" = 'policy criu' ] || exit 2\n\
             if grep -qs weft-criu.sources \"$NOTES/runs\"; then echo '  Candidate: 4.3-1ppa2.24.04'; exit 0; fi\n\
             printf '%s' \"$POLICY\"\n",
        ),
    ];
    for (name, body) in programs {
        let path = dir.path().join(name);
        std::fs::write(&path, body).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    let path = format!("{}:{}", dir.path().display(), std::env::var("PATH").unwrap_or_default());
    let out = Command::new("bash")
        .arg("-c")
        .arg(format!("set -euo pipefail\n{function}\n{step}"))
        .env("PATH", path)
        .env("NOTES", dir.path())
        .env("POLICY", policy)
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let runs = std::fs::read_to_string(dir.path().join("runs")).unwrap_or_default();
    Installed {
        runs: runs.lines().map(str::to_owned).collect(),
        said: String::from_utf8_lossy(&out.stderr).into_owned(),
    }
}

const SETTINGS: &str = " | DEBIAN_FRONTEND=noninteractive NEEDRESTART_SUSPEND=1";

#[test]
fn installs_criu_with_everything_else_in_one_run_where_the_archive_has_it() {
    let policy = "criu:\n  Installed: (none)\n  Candidate: 4.1.1-1\n  Version table:\n";
    let installed = install_packages(("ubuntu", "resolute"), policy);
    let everything =
        "install -y -qq ca-certificates curl git iproute2 nftables runc buildah passt uidmap criu";
    assert_eq!(installed.runs, ["update -qq".to_owned() + SETTINGS, everything.to_owned() + SETTINGS]);
    assert_eq!(installed.said, "");
}

#[test]
fn says_frozen_apps_start_afresh_where_the_archive_has_no_criu_and_installs_the_rest() {
    for policy in ["criu:\n  Installed: (none)\n  Candidate: (none)\n  Version table:\n", ""] {
        let installed = install_packages(("debian", "bookworm"), policy);
        let rest = "install -y -qq ca-certificates curl git iproute2 nftables runc buildah passt uidmap";
        assert_eq!(installed.runs, ["update -qq".to_owned() + SETTINGS, rest.to_owned() + SETTINGS]);
        assert!(installed.said.contains("CRIU is not in this system's archive"), "{}", installed.said);
    }
}

#[test]
fn installs_criu_from_its_ppa_with_everything_else_on_ubuntu_24_04() {
    let installed = install_packages(
        ("ubuntu", "noble"),
        "criu:\n  Installed: (none)\n  Candidate: (none)\n  Version table:\n",
    );
    let everything =
        "install -y -qq ca-certificates curl git iproute2 nftables runc buildah passt uidmap criu";
    assert_eq!(installed.runs.len(), 3, "{:?}", installed.runs);
    assert_eq!(installed.runs.first(), Some(&("update -qq".to_owned() + SETTINGS)));
    assert!(
        installed.runs.get(1).is_some_and(|run| run.contains("weft-criu.sources")),
        "{:?}",
        installed.runs
    );
    assert_eq!(installed.runs.get(2), Some(&(everything.to_owned() + SETTINGS)), "one install, CRIU in it");
    assert_eq!(installed.said, "");
}
