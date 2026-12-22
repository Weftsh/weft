//! pasta makes every app's network (decision 0166) in a user namespace of the app's user, which Ubuntu 24.04 lets only
//! a program its AppArmor profile allows make, and its passt ships no profile for pasta: the install gives it the one
//! Ubuntu gives runc, where the kernel restricts and nothing else is pasta's.

use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::Command;

use weft_testkit::TempDir;

use super::tests::{at, script};

/// What the script's `pasta_may_make_namespaces` did, with the kernel's switch reading `switch` (or missing), the
/// profiles in `profiles`, and an `apparmor_parser` that only notes what it was asked to load.
struct Ran {
    written: Option<String>,
    loaded: String,
}

fn run(switch: Option<&str>, profiles: &[(&str, &str)]) -> Ran {
    let script = script();
    let function = &script[at(&script, "# pasta: begin")..at(&script, "# pasta: end")];
    let dir = TempDir::new("install-pasta");
    let (kernel, apparmor) = (dir.path().join("switch"), dir.path().join("apparmor.d"));
    if let Some(value) = switch {
        std::fs::write(&kernel, format!("{value}\n")).unwrap();
    }
    std::fs::create_dir_all(apparmor.join("abstractions")).unwrap();
    for (name, text) in profiles {
        std::fs::write(apparmor.join(name), text).unwrap();
    }
    let parser = dir.path().join("apparmor_parser");
    let noted = dir.path().join("loaded");
    std::fs::write(&parser, format!("#!/bin/sh\necho \"$@\" >> '{}'\n", noted.display())).unwrap();
    std::fs::set_permissions(&parser, std::fs::Permissions::from_mode(0o755)).unwrap();
    let whole = crate::install_whole::WHOLE;
    let run = format!("set -euo pipefail\n{whole}{function}\npasta_may_make_namespaces \"$1\" \"$2\" \"$3\"");
    let out = Command::new("bash")
        .args(["-c", &run, "pasta"])
        .args([&kernel, &apparmor, &parser])
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let written = std::fs::read_to_string(apparmor.join("usr.bin.pasta")).ok();
    let loaded = std::fs::read_to_string(&noted).unwrap_or_default();
    let loaded = loaded.replace(&apparmor.display().to_string(), "<apparmor.d>");
    Ran { written: written.filter(|_| !profiles.iter().any(|(name, _)| *name == "usr.bin.pasta")), loaded }
}

/// The passt package's own files on Ubuntu 24.04: a profile for passt alone, and an abstraction naming pasta's helper.
const NOBLE: &[(&str, &str)] = &[
    (
        "usr.bin.passt",
        "abi <abi/3.0>,\nprofile passt /usr/bin/passt{,.avx2} {\n  include <abstractions/passt>\n}\n",
    ),
    ("abstractions/pasta", "  /usr/bin/pasta.avx2\t\t\tix,\t# arch_avx2_exec(), arch.c\n"),
];

#[test]
fn gives_pasta_runcs_profile_where_apparmor_restricts_user_namespaces_and_pasta_has_none() {
    let ran = run(Some("1"), NOBLE);
    let profile = ran.written.expect("a profile for pasta");
    assert!(profile.contains("abi <abi/4.0>,"), "{profile}");
    assert!(
        profile.contains("profile pasta /usr/bin/pasta{,.avx2} flags=(unconfined) {\n  userns,\n}"),
        "{profile}"
    );
    assert!(profile.starts_with("# Weft's (decision 0166)"), "says whose it is: {profile}");
    assert_eq!(ran.loaded, "-r <apparmor.d>/usr.bin.pasta\n", "and loads it");
}

#[test]
fn leaves_apparmor_alone_where_nothing_restricts_user_namespaces() {
    for switch in [Some("0"), None] {
        let ran = run(switch, NOBLE);
        assert_eq!((ran.written, ran.loaded.as_str()), (None, ""), "{switch:?}");
    }
}

#[test]
fn leaves_pastas_own_profile_as_its_package_ships_it() {
    let own = "abi <abi/3.0>,\ninclude <tunables/global>\n\nprofile pasta /usr/bin/pasta{,.avx2} flags=(attach_disconnected) {\n  include <abstractions/pasta>\n  userns,\n}\n";
    for name in ["usr.bin.pasta", "passt-and-pasta"] {
        let ran = run(Some("1"), &[NOBLE[0], NOBLE[1], (name, own)]);
        assert_eq!((ran.written, ran.loaded.as_str()), (None, ""), "{name}");
    }
}

#[test]
fn runs_after_passt_is_installed() {
    let script = script();
    let installed =
        at(&script, "archive_packages ca-certificates curl git iproute2 nftables runc buildah passt");
    let called =
        at(&script, "pasta_may_make_namespaces /proc/sys/kernel/apparmor_restrict_unprivileged_userns");
    assert!(installed < at(&script, "# pasta: begin") && at(&script, "# pasta: end") < called);
    assert!(called < at(&script, "# releases: begin"), "before the agent that runs pasta is in place");
    assert!(Path::new("/proc/sys/kernel").is_dir(), "the switch's folder, on every Linux the tests run on");
}

#[test]
fn configures_buildah_to_search_docker_hub_for_unqualified_images() {
    let script = script();
    assert!(
        script.contains("install -d -m 0755 /etc/containers/registries.conf.d\n"),
        "creates registries.conf.d"
    );
    assert!(
        script.contains(
            "whole /etc/containers/registries.conf.d/99-weft-dockerhub.conf <<'WEFT_REGISTRIES'\n\
             unqualified-search-registries = [\"docker.io\"]\nWEFT_REGISTRIES\n"
        ),
        "configures unqualified Docker Hub image resolution"
    );
}
