//! The uninstall the install leaves behind, run with every command it calls stood in for (decision 0063).

use std::path::{Path, PathBuf};
use std::process::Command;

use weft_testkit::{TempDir, write_program};

use super::tests::{at, script};
use crate::uninstall::UNINSTALL;

#[path = "install_uninstall_etc_weft_tests.rs"]
mod etc_weft_tests;

#[path = "install_uninstall_left_tests.rs"]
mod left_tests;

struct UninstallRun {
    calls: Vec<String>,
    said: String,
    root: PathBuf,
    #[allow(dead_code)]
    dir: TempDir,
}

/// Runs `UNINSTALL` under `WEFT_UNINSTALL_ROOT` with every command it calls stood in for by one that writes
/// down how it was called (`id` says root, `pgrep` finds nothing left, `grep` finds no profile of Weft's for
/// pasta): what it would do to a server, in order. `control_plane` writes the marker the script uses to keep
/// shared control-plane state (decision 0205).
fn uninstall_against(control_plane: bool, grep: &str) -> UninstallRun {
    uninstall_with(control_plane, grep, &[])
}

/// The same on a server that has these `files` too.
fn uninstall_with(control_plane: bool, grep: &str, files: &[&str]) -> UninstallRun {
    let dir = TempDir::new("uninstall");
    let root = dir.path().join("root");
    std::fs::create_dir_all(root.join("etc/weft")).unwrap();
    std::fs::create_dir_all(root.join("etc/systemd/system")).unwrap();
    std::fs::create_dir_all(root.join("usr/local/bin")).unwrap();
    std::fs::create_dir_all(root.join("var/lib/weft-runtime/containers/state")).unwrap();
    for file in files {
        let file = root.join(file.trim_start_matches('/'));
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, "").unwrap();
    }
    if control_plane {
        std::fs::write(
            root.join("etc/weft/control-plane.env"),
            "WEFT_GITHUB_APP_KEY=/etc/weft/github-app.pem\n",
        )
        .unwrap();
        // Contents must not look like a real credential to the secret scan; presence of the file is what matters.
        std::fs::write(root.join("etc/weft/github-app.pem"), "not-a-real-key\n").unwrap();
        std::fs::write(root.join("etc/weft/token"), "operator-token\n").unwrap();
    }
    let log = dir.path().join("calls");
    let bin = dir.path().join("bin");
    std::fs::create_dir_all(&bin).unwrap();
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
        ("chown", ""),
        ("chmod", "exec /bin/chmod \"$@\""),
        ("find", "exec /usr/bin/find \"$@\""),
        ("getent", "[ \"$1\" = group ] && [ \"$2\" = weft ]; exit $?"),
        ("nft", ""),
        ("runc", "[ \"$3\" = list ] && echo prj_a.rev_1.web; exit 0"),
        ("awk", "echo /var/lib/weft-runtime/pins/prj_a.rev_1.web/build"),
        ("umount", ""),
        ("grep", grep),
        ("apparmor_parser", ""),
    ] {
        let stand_in = bin.join(name);
        let line = format!("#!/bin/sh\necho \"{name} $*\" >> {}\n{body}\n", log.display());
        write_program(&stand_in, &line);
    }
    let out = Command::new("/bin/sh")
        .args(["-c", UNINSTALL])
        .env_clear()
        .env("PATH", &bin)
        .env("WEFT_UNINSTALL_ROOT", &root)
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let root_s = root.display().to_string();
    let calls = std::fs::read_to_string(&log)
        .unwrap()
        .lines()
        .filter(|l| !l.starts_with("id ") && !l.starts_with("awk "))
        .map(|l| l.replace(&root_s, ""))
        .collect();
    UninstallRun { calls, said: String::from_utf8_lossy(&out.stdout).into_owned(), root, dir }
}

fn uninstall_calls() -> (Vec<String>, String) {
    let run = uninstall_against(false, "exit 1");
    (run.calls, run.said)
}

fn uninstall_calls_where(grep: &str) -> (Vec<String>, String) {
    let run = uninstall_against(false, grep);
    (run.calls, run.said)
}

#[test]
fn leaves_weft_uninstall_behind_which_takes_it_all_off_again() {
    let script = script();
    let body =
        script.split("<<'WEFT_UNINSTALL'\n").nth(1).and_then(|rest| rest.split("WEFT_UNINSTALL\n").next());
    assert_eq!(body, Some(UNINSTALL), "written as it is");
    assert!(at(&script, "chmod 0755 /usr/local/bin/weft-uninstall") < at(&script, "\nsystemctl restart"));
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
            &format!("nft delete table inet {}", weft_domain::ssh::guard_rules::SSH_GUARD_TABLE),
            "grep -qs ^# Weft's (decision 0166) /etc/apparmor.d/usr.bin.pasta",
            "rm -f /etc/apt/keyrings/weft-criu.asc /etc/apt/sources.list.d/weft-criu.sources \
             /etc/apt/preferences.d/weft-criu",
            "rm -f /etc/containers/registries.conf.d/99-weft-dockerhub.conf",
            "rm -f /etc/systemd/system/weft-agent.service.d/99-weft-nofile.conf",
            "rmdir /etc/systemd/system/weft-agent.service.d",
            "rm -f /etc/systemd/system/weft-runtime.service.d/99-weft-nofile.conf",
            "rmdir /etc/systemd/system/weft-runtime.service.d",
            "rm -f /etc/systemd/system/weft-router.service.d/99-weft-nofile.conf",
            "rmdir /etc/systemd/system/weft-router.service.d",
            "rm -rf /var/lib/weft /var/lib/weft-runtime /etc/weft/agent.env /etc/weft/router.env /etc/weft/firewall.nft \
             /etc/weft/ssh-guard \
             /etc/systemd/system/weft-agent.service /etc/systemd/system/weft-runtime.service \
             /etc/systemd/system/weft-router.service \
             /etc/systemd/system/weft-firewall.service /etc/systemd/system/weft-edge.service \
             /etc/systemd/system/weft-edge.path /usr/local/bin/weft-agent /usr/local/bin/weft-router \
             /usr/local/lib/weft /usr/local/bin/weft-ssh-keys-only /usr/local/bin/weft-ssh-guard",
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

/// The command that turned SSH passwords off goes, and its setting stays: said where it is there, and only there.
#[test]
fn leaves_ssh_passwords_off_where_root_turned_them_off_and_says_so() {
    use weft_domain::ssh::keys_only::{COMMAND_FILE, KEYS_ONLY_FILE};
    for control_plane in [false, true] {
        let run = uninstall_with(control_plane, "exit 1", &[KEYS_ONLY_FILE]);
        let removed = |path: &str| {
            run.calls.iter().any(|call| call.starts_with("rm ") && call.split(' ').any(|word| word == path))
        };
        assert!(removed(COMMAND_FILE) && !removed(KEYS_ONLY_FILE), "{:?}", run.calls);
        let last = run.said.lines().last().unwrap();
        assert!(last.starts_with("SSH passwords stay off"), "{last}");
        assert!(last.contains(&format!("sudo rm {KEYS_ONLY_FILE} && sudo systemctl reload ssh")), "{last}");
        assert!(!uninstall_against(control_plane, "exit 1").said.contains("SSH"));
    }
}

/// Their data is in the agent's folder, and their containers are the runtime service's as an app's are (decision 2051).
#[test]
fn takes_the_marketplace_services_and_their_data_and_says_how_many_there_were() {
    let of = |id: &str| format!("/var/lib/weft/services/{id}/data/table");
    let (one, other) = (of("svc_1"), of("svc_2"));
    for control_plane in [false, true] {
        // A file there is no service.
        let files = [one.as_str(), other.as_str(), "/var/lib/weft/services/left"];
        let run = uninstall_with(control_plane, "exit 1", &files);
        let at = |call: &str| run.calls.iter().position(|made| made.starts_with(call)).unwrap();
        assert!(
            at("runc --root /var/lib/weft-runtime/containers/state delete") < at("rm -rf /var/lib/weft ")
        );
        let said = "Marketplace services taken off with it, and their data: 2.";
        assert!(run.said.lines().last().unwrap().starts_with(said), "{}", run.said);
        let none = uninstall_with(control_plane, "exit 1", &["/var/lib/weft/services/left"]);
        assert!(!none.said.contains("Marketplace"), "{}", none.said);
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

/// A host that also runs the control plane (decision 0205): uninstalling the agent must not `userdel weft`,
/// must not `chgrp root /etc/weft`, and must heal the folder to `root:weft` `0750` so secrets such as
/// `WEFT_GITHUB_APP_KEY` stay readable when the control plane next starts, giving none of them to `weft`, whom the
/// agent and the apps run as.
#[test]
fn with_a_co_located_control_plane_keeps_weft_user_and_etc_weft_permissions() {
    let run = uninstall_against(true, "exit 1");
    assert!(
        run.calls.iter().all(|c| !c.starts_with("userdel ")),
        "must not remove the weft user while the control plane is here: {calls:?}",
        calls = run.calls
    );
    assert!(
        run.calls.iter().all(|c| !c.starts_with("chgrp root")),
        "must not chgrp root /etc/weft while the control plane is here: {calls:?}",
        calls = run.calls
    );
    let healed: Vec<_> = run.calls.iter().filter(|c| c.starts_with("ch") || c.starts_with("find ")).collect();
    assert_eq!(
        healed,
        ["chown root:weft /etc/weft", "chmod 0750 /etc/weft"],
        "the folder, and nothing in it"
    );
    assert!(
        run.calls.iter().any(|c| c.starts_with("rm -rf ") && c.contains("/etc/weft/agent.env")),
        "still takes the agent's settings off: {calls:?}",
        calls = run.calls
    );
    let removed: Vec<&str> = run
        .calls
        .iter()
        .filter(|call| call.starts_with("rm "))
        .flat_map(|call| call.split(' ').skip(2))
        .collect();
    for keep in ["/etc/weft/control-plane.env", "/etc/weft/github-app.pem", "/etc/weft/token", "/etc/weft"] {
        assert!(!removed.contains(&keep), "{keep} must stay; removed {removed:?}");
    }
    assert!(
        Path::new(&run.root).join("etc/weft/control-plane.env").is_file(),
        "control-plane.env must remain on disk"
    );
    assert!(
        Path::new(&run.root).join("etc/weft/github-app.pem").is_file(),
        "github-app.pem must remain on disk"
    );
    assert_eq!(
        run.said.trim(),
        "Weft's agent and router are off this server; the control plane's /etc/weft was left as it was"
    );
}

/// The same preserve path when only the control-plane unit is present (no env file yet).
#[test]
fn with_a_control_plane_unit_alone_keeps_weft_user_and_etc_weft_permissions() {
    let dir = TempDir::new("uninstall-unit");
    let root = dir.path().join("root");
    std::fs::create_dir_all(root.join("etc/weft")).unwrap();
    std::fs::create_dir_all(root.join("etc/systemd/system")).unwrap();
    std::fs::create_dir_all(root.join("usr/local/bin")).unwrap();
    std::fs::write(root.join("etc/systemd/system/weft-control-plane.service"), "[Service]\nUser=weft\n")
        .unwrap();
    let log = dir.path().join("calls");
    let bin = dir.path().join("bin");
    std::fs::create_dir_all(&bin).unwrap();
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
        ("chown", ""),
        ("chmod", "exec /bin/chmod \"$@\""),
        ("find", "exec /usr/bin/find \"$@\""),
        ("getent", "[ \"$1\" = group ] && [ \"$2\" = weft ]; exit $?"),
        ("nft", ""),
        ("runc", "exit 0"),
        ("awk", "exit 0"),
        ("umount", ""),
        ("grep", "exit 1"),
        ("apparmor_parser", ""),
    ] {
        let stand_in = bin.join(name);
        write_program(&stand_in, &format!("#!/bin/sh\necho \"{name} $*\" >> {}\n{body}\n", log.display()));
    }
    let out = Command::new("/bin/sh")
        .args(["-c", UNINSTALL])
        .env_clear()
        .env("PATH", &bin)
        .env("WEFT_UNINSTALL_ROOT", &root)
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let root_s = root.display().to_string();
    let calls: Vec<_> =
        std::fs::read_to_string(&log).unwrap().lines().map(|l| l.replace(&root_s, "")).collect();
    assert!(calls.iter().all(|c| !c.starts_with("userdel ")), "{calls:?}");
    assert!(calls.iter().all(|c| !c.starts_with("chgrp root")), "{calls:?}");
    assert!(calls.iter().any(|c| c == "chown root:weft /etc/weft"), "{calls:?}");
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
