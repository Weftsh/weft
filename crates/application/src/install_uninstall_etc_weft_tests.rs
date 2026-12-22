//! A multi-file `/etc/weft` tree after an uninstall beside a control plane (decision 0205).

use std::os::unix::fs::PermissionsExt;
use std::path::Path;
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

/// A control plane's `/etc/weft` with subdirectories and several secrets keeps every one of them, readable by whom it
/// was; the folder itself is healed, since an uninstall before decision 0205 left it to root alone.
#[test]
fn heals_the_folder_and_leaves_every_file_of_the_control_planes_as_it_was() {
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
    // How the control plane reads its secrets is between it and whoever put them there: weft's group is the agent's and
    // the apps', and a control plane that read them by another group no longer would.
    let healed: Vec<_> = calls.iter().filter(|c| c.starts_with("ch")).collect();
    assert_eq!(healed, ["chown root:weft /etc/weft", "chmod 0750 /etc/weft"], "{calls:?}");

    assert!(!etc.join("agent.env").exists(), "agent.env must be removed");
    assert_eq!(mode_of(&etc), 0o750, "top /etc/weft");
    for (rel, body, mode) in files {
        let path = etc.join(rel);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), *body, "{rel} must remain");
        assert_eq!(mode_of(&path), *mode, "{rel} is as it was");
    }
    assert_eq!((mode_of(&etc.join("keys")), mode_of(&etc.join("tls"))), (0o755, 0o777), "as they were");
}
