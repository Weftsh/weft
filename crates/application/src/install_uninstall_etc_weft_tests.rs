//! Multi-file `/etc/weft` tree heal after uninstall beside a control plane (decision 0205).

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;

use weft_testkit::TempDir;

use crate::uninstall::UNINSTALL;

fn mode_of(path: &Path) -> u32 {
    std::fs::metadata(path).unwrap().permissions().mode() & 0o777
}

fn stand_ins(bin: &Path, log: &Path) {
    std::fs::create_dir_all(bin).unwrap();
    for (name, body) in [
        ("id", "[ \"$1\" = -u ] && echo 0; exit 0"),
        ("pgrep", "exit 1"),
        ("systemctl", ""),
        ("pkill", ""),
        ("rm", "exec /bin/rm \"$@\""),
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
        let path = bin.join(name);
        std::fs::write(&path, format!("#!/bin/sh\necho \"{name} $*\" >> {}\n{body}\n", log.display()))
            .unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
}

/// A control-plane `/etc/weft` with subdirectories and several secret/config files keeps every
/// entry, heals directory modes to `0750`, and strips world bits without loosening `0600` secrets.
#[test]
fn heals_every_entry_in_a_multi_file_control_plane_etc_weft_tree() {
    let dir = TempDir::new("uninstall-etc-tree");
    let root = dir.path().join("root");
    let etc = root.join("etc/weft");
    std::fs::create_dir_all(etc.join("keys")).unwrap();
    std::fs::create_dir_all(etc.join("tls")).unwrap();
    std::fs::create_dir_all(root.join("etc/systemd/system")).unwrap();
    std::fs::create_dir_all(root.join("usr/local/bin")).unwrap();

    let files: &[(&str, &str, u32)] = &[
        ("control-plane.env", "WEFT_GITHUB_APP_KEY=/etc/weft/github-app.pem\n", 0o644),
        ("github-app.pem", "not-a-real-key\n", 0o644),
        ("token", "operator-token\n", 0o600),
        ("keys/extra.pem", "also-not-real\n", 0o666),
        ("tls/server.pem", "tls-not-real\n", 0o640),
    ];
    for (rel, body, mode) in files {
        let path = etc.join(rel);
        std::fs::write(&path, body).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(*mode)).unwrap();
    }
    // Agent settings that uninstall must still remove.
    std::fs::write(etc.join("agent.env"), "WEFT_AGENT_TOKEN=x\n").unwrap();
    std::fs::set_permissions(&etc, std::fs::Permissions::from_mode(0o755)).unwrap();
    std::fs::set_permissions(etc.join("keys"), std::fs::Permissions::from_mode(0o755)).unwrap();
    std::fs::set_permissions(etc.join("tls"), std::fs::Permissions::from_mode(0o777)).unwrap();

    let log = dir.path().join("calls");
    let bin = dir.path().join("bin");
    stand_ins(&bin, &log);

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
    assert!(calls.iter().any(|c| c == "chown -R root:weft /etc/weft"), "{calls:?}");

    assert!(!etc.join("agent.env").exists(), "agent.env must be removed");
    for (rel, _, _) in files {
        let path = etc.join(rel);
        assert!(path.is_file(), "{rel} must remain");
    }
    assert!(etc.join("keys").is_dir());
    assert!(etc.join("tls").is_dir());

    assert_eq!(mode_of(&etc), 0o750, "top /etc/weft");
    assert_eq!(mode_of(&etc.join("keys")), 0o750, "keys/");
    assert_eq!(mode_of(&etc.join("tls")), 0o750, "tls/");

    assert_eq!(mode_of(&etc.join("token")) & 0o077, 0, "token stays owner-only");
    assert_eq!(mode_of(&etc.join("token")), 0o600, "token mode must not be loosened");
    for rel in ["control-plane.env", "github-app.pem", "keys/extra.pem", "tls/server.pem"] {
        let mode = mode_of(&etc.join(rel));
        assert_eq!(mode & 0o007, 0, "{rel} must not be world-accessible, got {mode:o}");
    }
}

/// Paths kept under `/etc/weft` after a co-located uninstall, for the call-log assertion helpers.
fn kept_paths(root: &Path) -> Vec<PathBuf> {
    let mut paths = Vec::new();
    let etc = root.join("etc/weft");
    fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
        for entry in std::fs::read_dir(dir).unwrap() {
            let entry = entry.unwrap();
            let path = entry.path();
            out.push(path.clone());
            if path.is_dir() {
                walk(&path, out);
            }
        }
    }
    if etc.is_dir() {
        paths.push(etc.clone());
        walk(&etc, &mut paths);
    }
    paths
}

#[test]
fn every_remaining_etc_weft_entry_has_a_safe_mode_after_uninstall() {
    let dir = TempDir::new("uninstall-etc-modes");
    let root = dir.path().join("root");
    let etc = root.join("etc/weft");
    std::fs::create_dir_all(etc.join("nested/deep")).unwrap();
    std::fs::create_dir_all(root.join("etc/systemd/system")).unwrap();
    std::fs::create_dir_all(root.join("usr/local/bin")).unwrap();
    std::fs::write(etc.join("control-plane.env"), "WEFT_LISTEN=0.0.0.0:4700\n").unwrap();
    std::fs::write(etc.join("github-app.pem"), "not-a-real-key\n").unwrap();
    std::fs::write(etc.join("nested/deep/secret.pem"), "nested-not-real\n").unwrap();
    std::fs::set_permissions(etc.join("nested/deep/secret.pem"), std::fs::Permissions::from_mode(0o644))
        .unwrap();

    let log = dir.path().join("calls");
    stand_ins(&dir.path().join("bin"), &log);
    let out = Command::new("/bin/sh")
        .args(["-c", UNINSTALL])
        .env_clear()
        .env("PATH", dir.path().join("bin"))
        .env("WEFT_UNINSTALL_ROOT", &root)
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));

    for path in kept_paths(&root) {
        let mode = mode_of(&path);
        if path.is_dir() {
            assert_eq!(mode, 0o750, "{} mode {mode:o}", path.display());
        } else {
            assert_eq!(mode & 0o007, 0, "{} world bits {mode:o}", path.display());
        }
    }
}
