//! Fail-loud `/etc/weft` verify and heal-before-restart (decision 0205).

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;

use super::sandbox::{HealthServer, Sandbox, repo_root};

fn temp_dir(label: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "weft-etc-weft-{label}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).expect("clock").as_nanos()
    ));
    std::fs::create_dir_all(&dir).expect("mkdir");
    dir
}

fn write_exe(path: &Path, body: &str) {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).expect("parent");
    }
    std::fs::write(path, body).expect("write");
    let mut perms = std::fs::metadata(path).expect("meta").permissions();
    perms.set_mode(0o755);
    std::fs::set_permissions(path, perms).expect("chmod");
}

fn run_verify(etc: &Path, shim: &Path) -> std::process::Output {
    let script = repo_root().join(".github/deploy/etc-weft.sh");
    let path = format!("{}:{}", shim.display(), std::env::var("PATH").unwrap_or_default());
    Command::new("bash")
        .arg(&script)
        .arg("verify")
        .env("PATH", path)
        .env("WEFT_DEPLOY_ETC_WEFT", etc)
        .env_remove("WEFT_DEPLOY_SKIP_ETC_WEFT_VERIFY")
        .output()
        .expect("run verify")
}

/// A tree whose top directory is not `root:weft` `750` must fail the post-deploy smoke check.
#[test]
fn verify_fails_loud_when_etc_weft_mode_drifted() {
    let root = temp_dir("drift");
    let etc = root.join("etc/weft");
    let shim = root.join("shim");
    std::fs::create_dir_all(&etc).expect("etc");
    std::fs::create_dir_all(etc.join("keys")).expect("keys");
    std::fs::write(etc.join("control-plane.env"), "WEFT_LISTEN=0.0.0.0:4700\n").expect("env");
    std::fs::write(etc.join("github-app.pem"), "not-a-real-key\n").expect("pem");
    std::fs::write(etc.join("keys/extra.pem"), "also-not-real\n").expect("extra");
    // World-readable secret — verify must refuse.
    std::fs::set_permissions(etc.join("github-app.pem"), std::fs::Permissions::from_mode(0o644))
        .expect("world pem");
    std::fs::set_permissions(&etc, std::fs::Permissions::from_mode(0o755)).expect("dir 755");

    write_exe(&shim.join("getent"), "#!/bin/sh\n[ \"$1\" = group ] && [ \"$2\" = weft ] && exit 0\nexit 2\n");
    // Report drifted ownership even though this sandbox cannot chown to root:weft.
    write_exe(
        &shim.join("stat"),
        "#!/bin/sh\ncase \"$1\" in\n  -c) shift; fmt=$1; shift; path=$1 ;;\n  *) exec /usr/bin/stat \"$@\" ;;\nesac\ncase \"$fmt\" in\n  %U) echo nobody ;;\n  %G) echo root ;;\n  %a) /usr/bin/stat -c '%a' \"$path\" ;;\n  *) echo \"stat: bad format $fmt\" >&2; exit 1 ;;\nesac\n",
    );
    write_exe(&shim.join("id"), "#!/bin/sh\nexit 1\n");

    let out = run_verify(&etc, &shim);
    assert!(!out.status.success(), "drifted /etc/weft must fail verify");
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(
        err.contains("ownership or mode drifted") || err.contains("want root:weft"),
        "expected a clear diagnostic, got: {err}"
    );
    assert!(
        err.contains("world-readable") || err.contains("want root:weft"),
        "expected world-readable or ownership diagnostic: {err}"
    );
    let _ = std::fs::remove_dir_all(&root);
}

/// A healthy tree (reported as root:weft, no world bits) passes verify.
#[test]
fn verify_passes_a_healthy_etc_weft_tree() {
    let root = temp_dir("healthy");
    let etc = root.join("etc/weft");
    let shim = root.join("shim");
    std::fs::create_dir_all(etc.join("keys")).expect("keys");
    std::fs::write(etc.join("control-plane.env"), "WEFT_LISTEN=0.0.0.0:4700\n").expect("env");
    std::fs::write(etc.join("github-app.pem"), "not-a-real-key\n").expect("pem");
    std::fs::write(etc.join("keys/extra.pem"), "also-not-real\n").expect("extra");
    std::fs::write(etc.join("token"), "operator-token\n").expect("token");
    for path in [&etc, &etc.join("keys")] {
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o750)).expect("dir");
    }
    for name in ["control-plane.env", "github-app.pem", "keys/extra.pem"] {
        std::fs::set_permissions(etc.join(name), std::fs::Permissions::from_mode(0o640)).expect("file");
    }
    std::fs::set_permissions(etc.join("token"), std::fs::Permissions::from_mode(0o600)).expect("token");

    write_exe(&shim.join("getent"), "#!/bin/sh\n[ \"$1\" = group ] && [ \"$2\" = weft ] && exit 0\nexit 2\n");
    write_exe(
        &shim.join("stat"),
        "#!/bin/sh\ncase \"$1\" in\n  -c) shift; fmt=$1; shift; path=$1 ;;\n  *) exec /usr/bin/stat \"$@\" ;;\nesac\ncase \"$fmt\" in\n  %U) echo root ;;\n  %G) echo weft ;;\n  %a) /usr/bin/stat -c '%a' \"$path\" ;;\n  *) echo \"stat: bad format $fmt\" >&2; exit 1 ;;\nesac\n",
    );
    write_exe(&shim.join("id"), "#!/bin/sh\nexit 1\n");

    let out = run_verify(&etc, &shim);
    assert!(
        out.status.success(),
        "healthy tree must pass: stderr={} stdout={}",
        String::from_utf8_lossy(&out.stderr),
        String::from_utf8_lossy(&out.stdout)
    );
    let said = String::from_utf8_lossy(&out.stdout);
    assert!(said.contains("ok:"), "{said}");
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn deploy_yml_and_etc_weft_sh_hold_the_fail_loud_smoke_check() {
    let problems = super::shape(&repo_root());
    assert_eq!(problems, Vec::<String>::new(), "{problems:?}");
    let yml = std::fs::read_to_string(repo_root().join(".github/workflows/deploy.yml")).expect("yml");
    assert!(
        yml.contains("bash /var/lib/weft-deploy/etc-weft.sh verify"),
        "deploy.yml must fail loud on verify"
    );
    assert!(yml.contains("Verify /etc/weft ownership and mode"), "named verify step");
    assert!(
        !yml.contains("chown root:weft /etc/weft 2>/dev/null || true")
            || yml.contains("bash /var/lib/weft-deploy/etc-weft.sh heal"),
        "must not rely only on silent top-level chown"
    );
}

/// Deploy heals the whole `/etc/weft` tree to `root:weft` (dirs `0750`, files never world-readable)
/// before restarting the control plane (decision 0205).
#[test]
fn install_heals_etc_weft_ownership_before_restarting_the_control_plane() {
    let box_env = Sandbox::new("heal-etc-weft");
    let health = HealthServer::start("200 OK");
    // World-readable secrets must be tightened without being removed.
    std::fs::set_permissions(box_env.etc_weft.join("github-app.pem"), std::fs::Permissions::from_mode(0o644))
        .expect("chmod pem");

    let out = box_env.run_install(&health.url, "heal0205");
    assert!(
        out.status.success(),
        "expected healthy install: stderr={}",
        String::from_utf8_lossy(&out.stderr)
    );
    let heal = std::fs::read_to_string(&box_env.heal_log).expect("heal log");
    let etc = box_env.etc_weft.display().to_string();
    assert!(
        heal.contains(&format!("chown -R root:weft {etc}")),
        "expected chown -R root:weft before restart: {heal}"
    );
    assert!(
        heal.contains("chmod 0750") && heal.contains("chmod o-rwx"),
        "expected dir 0750 and file o-rwx heals: {heal}"
    );
    let systemctl = std::fs::read_to_string(&box_env.systemctl_log).expect("systemctl log");
    assert!(systemctl.contains("restart weft-control-plane"), "restart missing: {systemctl}");
    // Same log: chown/chmod must precede the restart the systemctl shim also records here.
    let chown_at = heal.find("chown -R root:weft").expect("chown");
    let chmod_at = heal.find("chmod 0750").expect("chmod");
    let restart_at = heal.find("systemctl restart weft-control-plane").expect("restart in heal log");
    assert!(chown_at < restart_at, "chown must precede restart:\n{heal}");
    assert!(chmod_at < restart_at, "chmod must precede restart:\n{heal}");
    assert!(
        box_env.etc_weft.join("github-app.pem").is_file(),
        "control-plane secrets under /etc/weft must stay"
    );
    let pem_mode =
        std::fs::metadata(box_env.etc_weft.join("github-app.pem")).expect("pem meta").permissions().mode()
            & 0o777;
    assert_eq!(pem_mode & 0o007, 0, "pem must not be world-accessible, got {pem_mode:o}");
}

/// deploy.yml's own lines as they were: a folder named by the run's number, which anyone can read, and a script run
/// as root from a name that never changed.
#[test]
fn refuses_a_deploy_that_runs_as_root_what_anyone_could_have_put_in_tmp() {
    for line in [
        "          dir=\"/tmp/weft-deploy-$GITHUB_RUN_ID\"",
        "          ssh \"${opts[@]}\" \"root@$DEPLOY_HOST\" \"bash /tmp/weft-etc-weft.sh verify\"",
    ] {
        assert_eq!(super::staged_in_tmp("deploy.yml", line).len(), 1, "{line}");
    }
    let root_only =
        "          dir=\"/var/lib/weft-deploy/incoming/$GITHUB_RUN_ID\"\n          # never in /tmp/ again";
    assert_eq!(super::staged_in_tmp("deploy.yml", root_only), Vec::<String>::new());
}
