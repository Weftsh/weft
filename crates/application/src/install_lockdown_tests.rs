//! The install script of a server Weft created locks it down (decision 0108); a connected server's does not.

use std::process::Command;

use weft_domain::{LOCKDOWN_TABLE, SECURITY_UPDATES, SSH_BY_KEY, lockdown_rules};
use weft_testkit::TempDir;

use super::tests::at;
use super::*;
use crate::install_whole::WHOLE;
use crate::lockdown::{APT_SETTINGS, SSH_DROP_IN, SYSCTL_SETTINGS};

fn script(locked_down: bool) -> String {
    let server = ServerId::parse("srv_abc").unwrap();
    install_script(&InstallSettings {
        server: &server,
        control_plane: "https://cp.example.com/",
        agent_token: "a-token-of-at-least-thirty-two-chars",
        releases: "https://github.com/weftsh/weft/releases/download",
        version: "0.1.0",
        release_key: None,
        locked_down,
    })
    .unwrap()
}

/// The lines of `script` from the one that starts with `from` to the one that is `to`, both kept.
fn lines(script: &str, from: &str, to: &str) -> String {
    let start = at(script, from);
    let end = start + at(&script[start..], &format!("\n{to}\n")) + to.len() + 2;
    script[start..end].to_owned()
}

/// Runs `part` of the script with the router's ports chosen, each of Weft's paths moved into `dir`.
fn run(part: &str, dir: &TempDir, paths: &[&str]) {
    let mut part = part.to_owned();
    for path in paths {
        part = part.replace(
            path,
            &dir.path().join(path.trim_start_matches('/').replace('/', "_")).to_string_lossy(),
        );
    }
    let ran = Command::new("sh")
        .arg("-c")
        .arg(format!("http_port=80; https_port=443\n{WHOLE}{part}"))
        .output()
        .unwrap();
    assert!(ran.status.success(), "{}", String::from_utf8_lossy(&ran.stderr));
}

fn read(dir: &TempDir, path: &str) -> String {
    std::fs::read_to_string(dir.path().join(path.trim_start_matches('/').replace('/', "_"))).unwrap()
}

#[test]
fn a_server_weft_made_loads_the_lockdown_with_its_app_ports_rules_at_every_boot() {
    let script = script(true);
    let firewall = at(&script, "whole /etc/weft/firewall.nft <<WEFT_FIREWALL\n");
    // In the one file the firewall's unit loads, after the router's ports are chosen and before it starts.
    assert!(at(&script, "https_port=\"$(router_port 443 8443)\"") < firewall);
    assert!(firewall < at(&script, "systemctl restart weft-firewall"));
}

#[test]
fn lets_in_the_ports_the_router_took() {
    let dir = TempDir::new("lockdown");
    let app_ports = firewall_rules(FIREWALL_TABLE);
    for (locked_down, rules) in
        [(true, app_ports.clone() + &lockdown_rules(LOCKDOWN_TABLE, "80", "443")), (false, app_ports)]
    {
        let part =
            lines(&script(locked_down), "whole /etc/weft/firewall.nft <<WEFT_FIREWALL", "WEFT_FIREWALL");
        run(&part, &dir, &["/etc/weft/firewall.nft"]);
        assert_eq!(read(&dir, "/etc/weft/firewall.nft"), rules);
    }
}

#[test]
fn writes_ssh_and_updates_as_the_domain_says_them() {
    let dir = TempDir::new("lockdown");
    let script = script(true);
    for (from, to) in [
        (format!("whole {SSH_DROP_IN} <<'WEFT_SSH'"), "WEFT_SSH"),
        (format!("whole {APT_SETTINGS} <<'WEFT_APT'"), "WEFT_APT"),
    ] {
        run(&lines(&script, &from, to), &dir, &[SSH_DROP_IN, APT_SETTINGS]);
    }
    assert_eq!(read(&dir, SSH_DROP_IN), SSH_BY_KEY);
    assert_eq!(read(&dir, APT_SETTINGS), SECURITY_UPDATES);
}

/// Runs the script's SSH part with an `sshd` that says `check` to `sshd -t`, saying what was reloaded and
/// whether the drop-in is still there.
fn ssh_part(check: i32) -> (String, bool) {
    let dir = TempDir::new("lockdown-ssh");
    for (name, body) in [
        ("sshd", format!("exit {check}")),
        ("systemctl", format!("echo \"$*\" >> {}/calls", dir.path().display())),
    ] {
        let file = dir.path().join(name);
        std::fs::write(&file, format!("#!/bin/sh\n{body}\n")).unwrap();
        std::fs::set_permissions(&file, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    }
    let part = lines(&script(true), "mkdir -p /etc/ssh/sshd_config.d", "fi")
        .replace("/etc/ssh/sshd_config.d", &dir.path().join("sshd_config.d").to_string_lossy())
        .replace("/run/sshd", &dir.path().join("run-sshd").to_string_lossy());
    let ran = Command::new("/bin/sh")
        .arg("-c")
        .arg(format!("{WHOLE}{part}"))
        .env("PATH", format!("{}:/usr/bin:/bin", dir.path().display()))
        .output()
        .unwrap();
    assert!(ran.status.success(), "{}", String::from_utf8_lossy(&ran.stderr));
    let calls = std::fs::read_to_string(dir.path().join("calls")).unwrap_or_default();
    (calls, dir.path().join("sshd_config.d/00-weft.conf").exists())
}

#[test]
fn takes_the_drop_in_back_where_sshd_would_not_start_with_it() {
    assert_eq!(ssh_part(0), ("try-reload-or-restart ssh.service\n".to_owned(), true));
    assert_eq!(ssh_part(1), (String::new(), false), "nothing reloaded, and nothing left for its next start");
}

#[test]
fn takes_the_first_security_updates_at_once_once_everything_it_needs_is_installed() {
    let script = script(true);
    let now = at(&script, "systemctl start --no-block apt-daily.service apt-daily-upgrade.service");
    assert!(at(&script, "archive_packages unattended-upgrades\n") < now);
    assert!(script.rfind("apt-get ").unwrap() < now, "nothing after it waits for apt's lock");
}

#[test]
fn a_connected_server_is_left_as_its_owner_keeps_it() {
    // What `weft-uninstall` would take off again is no part of what the install does.
    let script = script(false).replace(crate::uninstall::UNINSTALL, "");
    let kept = [
        LOCKDOWN_TABLE,
        SSH_DROP_IN,
        APT_SETTINGS,
        SYSCTL_SETTINGS,
        "unattended-upgrades",
        "sshd",
        "apt-daily",
    ];
    for kept in kept {
        assert!(!script.contains(kept), "a connected server's script names {kept}");
    }
}

#[test]
fn the_locked_down_script_reads_as_shell() {
    let dir = TempDir::new("lockdown");
    let file = dir.path().join("install.sh");
    std::fs::write(&file, script(true)).unwrap();
    let read = Command::new("sh").arg("-n").arg(&file).output().unwrap();
    assert!(read.status.success(), "{}", String::from_utf8_lossy(&read.stderr));
}
