//! The uninstall the install leaves behind, run with every command it calls stood in for (decision 0063).

use std::os::unix::fs::PermissionsExt;
use std::process::Command;

use weft_testkit::TempDir;

use super::tests::{at, script};
use crate::uninstall::UNINSTALL;

/// Runs `UNINSTALL` with every command it calls stood in for by one that writes down how it was called (`id` says
/// root, `pgrep` finds nothing left, `grep` finds no profile of Weft's for pasta): what it would do to a server, in
/// order.
fn uninstall_calls() -> (Vec<String>, String) {
    uninstall_calls_where("exit 1")
}

/// The same, with `grep` answering as `grep` says.
fn uninstall_calls_where(grep: &str) -> (Vec<String>, String) {
    let dir = TempDir::new("uninstall");
    let log = dir.path().join("calls");
    for (name, body) in [
        ("id", "[ \"$1\" = -u ] && echo 0; exit 0"),
        ("pgrep", "exit 1"),
        ("systemctl", ""),
        ("pkill", ""),
        ("rm", ""),
        ("userdel", ""),
        ("sleep", ""),
        ("rmdir", ""),
        ("chgrp", ""),
        ("nft", ""),
        ("runc", "[ \"$3\" = list ] && echo prj_a.rev_1.web; exit 0"),
        ("awk", "echo /var/lib/weft-runtime/pins/prj_a.rev_1.web/build"),
        ("umount", ""),
        ("grep", grep),
        ("apparmor_parser", ""),
    ] {
        let stand_in = dir.path().join(name);
        let line = format!("#!/bin/sh\necho \"{name} $*\" >> {}\n{body}\n", log.display());
        std::fs::write(&stand_in, line).unwrap();
        std::fs::set_permissions(&stand_in, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    let out =
        Command::new("/bin/sh").args(["-c", UNINSTALL]).env_clear().env("PATH", dir.path()).output().unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let calls = std::fs::read_to_string(&log).unwrap();
    let calls = calls
        .lines()
        .filter(|l| !l.starts_with("id ") && !l.starts_with("awk "))
        .map(str::to_owned)
        .collect();
    (calls, String::from_utf8_lossy(&out.stdout).into_owned())
}

#[test]
fn leaves_weft_uninstall_behind_which_takes_it_all_off_again() {
    let script = script();
    let body =
        script.split("<<'WEFT_UNINSTALL'\n").nth(1).and_then(|rest| rest.split("WEFT_UNINSTALL\n").next());
    assert_eq!(body, Some(UNINSTALL), "written as it is");
    assert!(at(&script, "chmod 0755 /usr/local/bin/weft-uninstall") < at(&script, "systemctl restart"));
    let (calls, said) = uninstall_calls();
    assert_eq!(
        calls,
        [
            "systemctl disable --now weft-agent weft-runtime weft-router weft-firewall weft-edge.path weft-edge.service",
            "pkill -KILL -u weft",
            "pgrep -u weft",
            "runc --root /var/lib/weft-runtime/containers/state list -q",
            "runc --root /var/lib/weft-runtime/containers/state delete --force prj_a.rev_1.web",
            "umount -l /var/lib/weft-runtime/pins/prj_a.rev_1.web/build",
            "nft delete table inet weft",
            &format!("nft delete table inet {}", weft_domain::LOCKDOWN_TABLE),
            "grep -qs ^# Weft's (decision 0166) /etc/apparmor.d/usr.bin.pasta",
            "rm -f /etc/apt/keyrings/weft-criu.asc /etc/apt/sources.list.d/weft-criu.sources \
             /etc/apt/preferences.d/weft-criu",
            "rm -rf /var/lib/weft /var/lib/weft-runtime /etc/weft/agent.env /etc/weft/router.env /etc/weft/firewall.nft \
             /etc/systemd/system/weft-agent.service /etc/systemd/system/weft-runtime.service \
             /etc/systemd/system/weft-router.service \
             /etc/systemd/system/weft-firewall.service /etc/systemd/system/weft-edge.service \
             /etc/systemd/system/weft-edge.path /usr/local/bin/weft-agent /usr/local/bin/weft-router \
             /usr/local/lib/weft",
            "systemctl daemon-reload",
            "userdel weft",
            "rmdir /etc/weft",
            "rm -f /usr/local/bin/weft-uninstall",
        ],
        "the services stop for good before their apps, the apps before their ports open and what they kept goes"
    );
    assert_eq!(
        said.trim(),
        "Weft is off this server: its agent, router and apps are stopped, and what they kept is gone"
    );
    for path in [
        "/etc/weft",
        "/var/lib/weft",
        "/etc/systemd/system/weft-agent.service",
        "/etc/systemd/system/weft-runtime.service",
        "/var/lib/weft-runtime",
        "/etc/systemd/system/weft-firewall.service",
        "/etc/weft/firewall.nft",
        "/etc/systemd/system/weft-edge.service",
        "/etc/systemd/system/weft-edge.path",
        "/usr/local/bin/",
        "/usr/local/lib/weft",
    ] {
        assert!(script.contains(path), "the install makes {path}, which it takes off");
    }
}

/// One-command self-host (decision 0060) keeps its control plane's settings in `/etc/weft` beside the agent's:
/// `control-plane.env` holds `WEFT_SECRET_KEY`, which every sealed secret in the database needs. Removing that
/// server takes off only what the install made there, and leaves the folder to whatever else is in it.
#[test]
fn keeps_what_a_self_hosted_control_plane_keeps_in_etc_weft() {
    let (calls, _) = uninstall_calls();
    let removed: Vec<&str> = calls
        .iter()
        .filter(|call| call.starts_with("rm "))
        .flat_map(|call| call.split(' ').skip(2))
        .collect();
    assert!(!removed.contains(&"/etc/weft"), "{calls:?}");
    assert!(
        removed.contains(&"/etc/weft/agent.env") && removed.contains(&"/etc/weft/router.env"),
        "{calls:?}"
    );
    assert!(calls.iter().all(|call| !call.contains("control-plane")), "{calls:?}");
}

/// The install gave pasta a profile where AppArmor kept it from making the apps' networks (decision 0166): taking
/// Weft off takes that profile off too, out of the kernel and off the disk, but only while it is the one Weft wrote,
/// never one pasta's own package put there since.
#[test]
fn takes_off_the_profile_it_gave_pasta_and_no_other() {
    let (calls, _) = uninstall_calls_where("exit 0");
    let grep = calls.iter().position(|call| call.starts_with("grep ")).unwrap();
    assert_eq!(
        calls.get(grep + 1..grep + 3),
        Some(
            &[
                "apparmor_parser -R /etc/apparmor.d/usr.bin.pasta".to_owned(),
                "rm -f /etc/apparmor.d/usr.bin.pasta".to_owned(),
            ][..]
        )
    );
    let (calls, _) = uninstall_calls();
    let touched: Vec<_> =
        calls.iter().filter(|call| call.contains("usr.bin.pasta") && !call.starts_with("grep ")).collect();
    assert!(touched.is_empty(), "{touched:?}");
    assert!(
        script().contains("\n# Weft's (decision 0166): "),
        "the line the uninstall knows Weft's profile by"
    );
}
