//! The install script fetches the archive's indexes again while a mirror is part way through a sync, as Ubuntu's
//! security archive was on 9 December 2026 ("File has unexpected size ... Mirror sync in progress?"), rather than stop
//! the install on the first miss; and it installs its packages once another apt run lets go of the lock, as one on a
//! fresh server may hold it while Weft's install starts, rather than stop at once.

use std::os::unix::fs::PermissionsExt;
use std::process::Command;

use weft_testkit::TempDir;

use super::tests::{at, script};
use super::{InstallSettings, ServerId, install_script};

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

/// What running the script's `archive_packages` did, with an `apt-get` that stops at once while another apt run holds
/// the lock, as apt does, or waits it out when given `DPkg::Lock::Timeout`, and whose first `refusals` installs fail as a
/// mirror part way through a sync makes a download fail; and a `sleep` that only notes how long it was asked to wait.
struct Packages {
    succeeded: bool,
    installs: Vec<String>,
    updates: usize,
    waits: Vec<String>,
    said: String,
}

fn install_with(locked: bool, refusals: usize) -> Packages {
    let script = script();
    let function = &script[at(&script, "# apt: begin")..at(&script, "# apt: end")];
    let dir = TempDir::new("install-apt-packages");
    let programs = [
        (
            "apt-get",
            "#!/bin/sh\nif [ \"$1\" = update ]; then echo update >> \"$NOTES/updates\"; exit 0; fi\n\
             echo \"$*\" >> \"$NOTES/installs\"\n\
             case \" $* \" in *' DPkg::Lock::Timeout='*) ;; *) if [ -n \"$LOCKED\" ]; then\n\
             echo 'E: Could not get lock /var/lib/dpkg/lock-frontend. It is held by process 1201 (unattended-upgr)' >&2\n\
             exit 100; fi ;; esac\n\
             [ \"$(wc -l < \"$NOTES/installs\")\" -gt \"$REFUSALS\" ] && exit 0\n\
             echo 'E: Failed to fetch http://archive.ubuntu.com/ubuntu/pool/main/r/runc/runc_1.3.3.deb  404  Not Found' >&2\n\
             exit 100\n",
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
        .arg(format!("set -euo pipefail\n{function}\narchive_packages runc passt"))
        .env("PATH", path)
        .env("NOTES", dir.path())
        .env("LOCKED", if locked { "1" } else { "" })
        .env("REFUSALS", refusals.to_string())
        .output()
        .unwrap();
    let read = |name: &str| std::fs::read_to_string(dir.path().join(name)).unwrap_or_default();
    Packages {
        succeeded: out.status.success(),
        installs: read("installs").lines().map(str::to_owned).collect(),
        updates: read("updates").lines().count(),
        waits: read("waits").lines().map(str::to_owned).collect(),
        said: String::from_utf8_lossy(&out.stderr).into_owned(),
    }
}

const WAITING_INSTALL: &str = "install -y -qq -o DPkg::Lock::Timeout=300 runc passt";

#[test]
fn installs_the_packages_once_when_nothing_stands_in_the_way() {
    let packages = install_with(false, 0);
    assert!(packages.succeeded, "{}", packages.said);
    assert_eq!(packages.installs, [WAITING_INSTALL]);
    assert_eq!((packages.updates, packages.waits.len()), (0, 0));
    assert_eq!(packages.said, "");
}

#[test]
fn waits_for_another_apt_run_to_let_go_of_the_lock_rather_than_stop_at_once() {
    let packages = install_with(true, 0);
    assert!(packages.succeeded, "the install goes on once the lock is free: {}", packages.said);
    assert_eq!(packages.installs, [WAITING_INSTALL], "one run, which waits for the lock itself");
    assert!(!packages.said.contains("Could not get lock"), "{}", packages.said);
}

#[test]
fn installs_again_with_fresh_indexes_when_a_mirror_refuses_a_download() {
    let packages = install_with(false, 2);
    assert!(packages.succeeded, "{}", packages.said);
    assert_eq!(packages.installs, [WAITING_INSTALL; 3]);
    assert_eq!(packages.updates, 2, "the indexes fetched afresh before each new try");
    assert_eq!(packages.waits, ["15", "15"]);
    assert!(packages.said.contains("404  Not Found"), "apt's own words are shown: {}", packages.said);
    assert!(packages.said.contains("tried again in 15 s"), "{}", packages.said);
}

#[test]
fn stops_the_install_with_apts_words_when_the_packages_never_install() {
    let packages = install_with(false, usize::MAX);
    assert!(!packages.succeeded, "the install stops");
    assert_eq!((packages.installs.len(), packages.updates), (3, 2));
    assert!(packages.said.contains("did not install after 3 tries"), "{}", packages.said);
}

#[test]
fn fetches_the_indexes_through_the_retrying_function_before_installing_anything() {
    let script = script();
    let body = &script[at(&script, "# apt: end")..];
    let fetched = at(body, "archive_indexes\n");
    assert!(fetched < at(body, "archive_packages "), "the indexes come first");
    assert!(
        !body.contains("apt-get install"),
        "every install goes through the function that waits and tries again"
    );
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
    // Through archive_packages only: pasta_keeps_tcp_alive (decision 0202) and pasta's AppArmor step touch the
    // real host and are held by their own tests, not this apt mock.
    let step = script[at(&script, "# needrestart")..at(&script, "pasta_keeps_tcp_alive")]
        .replace("criu_package /etc/apt ", &format!("criu_package {} ", apt.display()))
        .replace("/etc/os-release", &os_release.display().to_string());
    assert!(
        step.contains(&format!("criu_package {} ", apt.display()))
            && !step.contains("/etc/apt")
            && !step.contains("/etc/os-release")
            && !step.contains("pasta_keeps_tcp_alive")
            && step.contains("archive_packages"),
        "the step is the test's own apt run, never the machine's pasta upgrade: {step}"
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
        // The apt step also runs pasta_keeps_tcp_alive (decision 0202). These tests are about apt/criu only;
        // a new-enough pasta stand-in keeps that check a no-op so the suite does not depend on ambient pasta
        // (or try a real dpkg on Ubuntu 24.04). Keepalive upgrade itself is held in install_pasta_keepalive_tests.
        ("pasta", "#!/bin/sh\necho 'pasta 0.0~git20260120.386b5f5-1'\n"),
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
    let everything = "install -y -qq -o DPkg::Lock::Timeout=300 ca-certificates curl git iproute2 nftables runc buildah passt uidmap openssl libatomic1 criu";
    assert_eq!(installed.runs, ["update -qq".to_owned() + SETTINGS, everything.to_owned() + SETTINGS]);
    assert_eq!(installed.said, "");
}

#[test]
fn says_frozen_apps_start_afresh_where_the_archive_has_no_criu_and_installs_the_rest() {
    for policy in ["criu:\n  Installed: (none)\n  Candidate: (none)\n  Version table:\n", ""] {
        let installed = install_packages(("debian", "bookworm"), policy);
        let rest = "install -y -qq -o DPkg::Lock::Timeout=300 ca-certificates curl git iproute2 nftables runc buildah passt uidmap openssl libatomic1";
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
    let everything = "install -y -qq -o DPkg::Lock::Timeout=300 ca-certificates curl git iproute2 nftables runc buildah passt uidmap openssl libatomic1 criu";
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

/// The packages the script's one install of packages from the archive names, `$criu` left out.
fn archive_package_list(script: &str) -> Vec<String> {
    let line = script
        .lines()
        .find(|line| line.starts_with("archive_packages ca-certificates"))
        .expect("the script installs its packages from the archive");
    line.split_whitespace().skip(1).filter(|name| *name != "$criu").map(str::to_owned).collect()
}

#[test]
fn installs_libatomic1_which_node_25_and_later_from_nodejs_org_link() {
    // On 19 December 2026 the first deploy of a Node app (Node 26.15.1 from nodejs.org) on a server Weft made in
    // DigitalOcean stopped at `npm install`: "node: error while loading shared libraries: libatomic.so.1: cannot open
    // shared object file". Builds and apps see the server's own libraries, and the install left libatomic1 out.
    let server = ServerId::parse("srv_abc").unwrap();
    for locked_down in [false, true] {
        let settings = InstallSettings {
            server: &server,
            control_plane: "https://cp.example.com/",
            agent_token: "a-token-of-at-least-thirty-two-chars",
            releases: "https://github.com/weftsh/weft/releases/download",
            version: "0.1.0",
            release_key: None,
            locked_down,
        };
        let script = install_script(&settings).unwrap();
        let packages = archive_package_list(&script);
        assert!(packages.iter().any(|name| name == "libatomic1"), "locked down: {locked_down}: {packages:?}");
    }
}
