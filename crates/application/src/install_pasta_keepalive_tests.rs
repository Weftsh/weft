//! Ubuntu 24.04's pasta drops TCP keep-alives; the install upgrades it to Ubuntu 26.04's (decision 0202).

use std::os::unix::fs::PermissionsExt;
use std::process::Command;

use weft_testkit::TempDir;

use super::tests::{at, script};
use crate::install_pasta_keepalive::PASTA_KEEPALIVE;

/// What `pasta_keeps_tcp_alive` did, with a stand-in PATH whose `pasta` says `version`, and optional download bits.
struct Ran {
    status: i32,
    said: String,
    installed: Option<String>,
}

fn run(system: &str, machine: &str, version: &str, deb: Option<(&str, &str)>) -> Ran {
    let says = format!("#!/bin/sh\necho 'pasta {version}'\necho 'Copyright Red Hat'\n");
    run_with(system, machine, &says, "#!/bin/sh\nexit 1\n", deb)
}

/// [`run`] with the whole of the stand-ins for `pasta` and for `dpkg-query`.
fn run_with(system: &str, machine: &str, says: &str, package: &str, deb: Option<(&str, &str)>) -> Ran {
    let dir = TempDir::new("install-pasta-keepalive");
    let bin = dir.path().join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    let query = bin.join("dpkg-query");
    std::fs::write(&query, package).unwrap();
    std::fs::set_permissions(&query, std::fs::Permissions::from_mode(0o755)).unwrap();
    let pasta = bin.join("pasta");
    std::fs::write(&pasta, says).unwrap();
    std::fs::set_permissions(&pasta, std::fs::Permissions::from_mode(0o755)).unwrap();
    let noted = dir.path().join("installed");
    let dpkg = bin.join("dpkg");
    std::fs::write(
        &dpkg,
        format!(
            "#!/bin/sh\necho \"$*\" > '{}'\n# Pretend the new package's pasta is now on PATH.\ncat > '{}' <<'EOF'\n#!/bin/sh\necho 'pasta 0.0~git20260120.386b5f5-1'\nEOF\nchmod 755 '{}'\n",
            noted.display(),
            pasta.display(),
            pasta.display()
        ),
    )
    .unwrap();
    std::fs::set_permissions(&dpkg, std::fs::Permissions::from_mode(0o755)).unwrap();
    let curl = bin.join("curl");
    let sha = bin.join("sha256sum");
    if let Some((name, sum)) = deb {
        let package = dir.path().join(name);
        std::fs::write(&package, b"passt-deb").unwrap();
        std::fs::write(
            &curl,
            format!(
                "#!/bin/sh\n# last arg is the output file (-o PATH URL)\nout=\"\"\nwhile [ $# -gt 0 ]; do\n  case \"$1\" in -o) out=\"$2\"; shift 2 ;; *) shift ;; esac\ndone\ncp '{}' \"$out\"\n",
                package.display()
            ),
        )
        .unwrap();
        std::fs::write(
            &sha,
            format!(
                "#!/bin/sh\nread -r want _\ngot={sum}\nif [ \"$want\" = \"$got\" ]; then echo OK; exit 0; fi\necho BAD >&2; exit 1\n"
            ),
        )
        .unwrap();
    } else {
        std::fs::write(&curl, "#!/bin/sh\necho curl-failed >&2; exit 1\n").unwrap();
        std::fs::write(&sha, "#!/bin/sh\nexit 1\n").unwrap();
    }
    for tool in [&curl, &sha] {
        std::fs::set_permissions(tool, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    let body = format!(
        "set -euo pipefail\nPATH='{}:/usr/bin:/bin'\n{PASTA_KEEPALIVE}\npasta_keeps_tcp_alive \"$1\" \"$2\"\n",
        bin.display()
    );
    let out = Command::new("bash")
        .env("LC_ALL", "C")
        .args(["-c", &body, "pasta-keepalive"])
        .args([system, machine])
        .output()
        .unwrap();
    Ran {
        status: out.status.code().unwrap_or(1),
        said: String::from_utf8_lossy(&out.stderr).into_owned(),
        installed: std::fs::read_to_string(&noted).ok(),
    }
}

#[test]
fn leaves_a_new_enough_pasta_alone() {
    let ran = run("ubuntu:noble", "x86_64", "0.0~git20260120.386b5f5-1", None);
    assert_eq!(ran.status, 0, "{}", ran.said);
    assert!(ran.installed.is_none(), "did not run dpkg: {:?}", ran.installed);
}

#[test]
fn upgrades_ubuntu_24_04_when_pasta_is_too_old() {
    let sum = "49eaf773c120432bdf439d26d3de4d9867116580a819e6eba815b600c45b9840";
    let ran = run(
        "ubuntu:noble",
        "x86_64",
        "0.0~git20240220.1e6f92b-1",
        Some(("passt_0.0~git20260120.386b5f5-1_amd64.deb", sum)),
    );
    assert_eq!(ran.status, 0, "{}", ran.said);
    assert!(ran.said.contains("decision 0202"), "{}", ran.said);
    let installed = ran.installed.expect("dpkg ran");
    assert!(installed.contains("passt_0.0~git20260120.386b5f5-1_amd64.deb"), "{installed}");
    assert!(installed.contains("--force-confnew"), "{installed}");
}

#[test]
fn upgrades_arm64_from_ports() {
    let sum = "286241bcb83670aab48764820c4633b848c33d17ff56e20039b7ac52355930e4";
    let ran = run(
        "ubuntu:noble",
        "aarch64",
        "0.0~git20240220.1e6f92b-1",
        Some(("passt_0.0~git20260120.386b5f5-1_arm64.deb", sum)),
    );
    assert_eq!(ran.status, 0, "{}", ran.said);
    let installed = ran.installed.expect("dpkg ran");
    assert!(installed.contains("arm64.deb"), "{installed}");
}

#[test]
fn refuses_an_old_pasta_on_a_system_that_should_already_have_a_fixed_one() {
    let ran = run("debian:trixie", "x86_64", "0.0~git20240220.1e6f92b-1", None);
    assert_ne!(ran.status, 0, "must not leave an old pasta");
    assert!(ran.said.contains("keep-alives"), "{}", ran.said);
    assert!(ran.installed.is_none());
}

/// Debian 13's pasta writes its version to a buffer and leaves with `_exit`, so through a pipe it says nothing (passt
/// 2025_05_03, `conf.c`): its package says which one it is.
#[test]
fn asks_the_package_of_a_pasta_that_says_nothing_through_a_pipe() {
    let silent = "#!/bin/sh\nexit 0\n";
    let package = |version: &str| {
        format!("#!/bin/sh\n[ \"$*\" = '-W -f ${{Version}} passt' ] || exit 2\nprintf '%s' '{version}'\n")
    };
    let debian = run_with("debian:trixie", "x86_64", silent, &package("0.0~git20250503.587980c-2"), None);
    assert_eq!(debian.status, 0, "{}", debian.said);
    assert!(debian.installed.is_none());

    let old = run_with("debian:trixie", "x86_64", silent, &package("0.0~git20240220.1e6f92b-1"), None);
    assert_ne!(old.status, 0, "an old one is refused all the same");
    assert!(old.said.contains("0.0~git20240220.1e6f92b-1 does not acknowledge"), "names it: {}", old.said);

    let unknown = run_with("debian:trixie", "x86_64", silent, "#!/bin/sh\nexit 1\n", None);
    assert_ne!(unknown.status, 0, "one nobody knows the version of is refused");
    assert!(unknown.said.contains("of no known version"), "{}", unknown.said);
}

#[test]
fn refuses_a_download_whose_sum_does_not_match() {
    let bad = "0".repeat(64);
    let ran = run(
        "ubuntu:noble",
        "x86_64",
        "0.0~git20240220.1e6f92b-1",
        Some(("passt_0.0~git20260120.386b5f5-1_amd64.deb", bad.as_str())),
    );
    assert_ne!(ran.status, 0);
    assert!(ran.said.contains("did not match its sum"), "{}", ran.said);
    assert!(ran.installed.is_none(), "dpkg never ran on a bad sum");
}

#[test]
fn pins_match_the_runtime_upgrade() {
    // Must stay equal to `weft-adapter-runc`'s `network_upgrade::{PACKAGE` / `SUM_*` (decision 0202).
    assert!(PASTA_KEEPALIVE.contains("0.0~git20260120.386b5f5-1"));
    assert!(PASTA_KEEPALIVE.contains("49eaf773c120432bdf439d26d3de4d9867116580a819e6eba815b600c45b9840"));
    assert!(PASTA_KEEPALIVE.contains("286241bcb83670aab48764820c4633b848c33d17ff56e20039b7ac52355930e4"));
}

#[test]
fn runs_after_passt_is_installed_and_before_apparmor() {
    let script = script();
    let packages =
        at(&script, "archive_packages ca-certificates curl git iproute2 nftables runc buildah passt");
    let call = at(
        &script,
        "pasta_keeps_tcp_alive \"$(. /etc/os-release 2>/dev/null; echo \"${ID:-}:${VERSION_CODENAME:-}\")\" \"$(uname -m)\"",
    );
    let apparmor =
        at(&script, "pasta_may_make_namespaces /proc/sys/kernel/apparmor_restrict_unprivileged_userns");
    assert!(packages < at(&script, "# pasta-keepalive: begin"));
    assert!(at(&script, "# pasta-keepalive: end") < call);
    assert!(call < at(&script, "# pasta: begin") && at(&script, "# pasta: end") < apparmor);
}
