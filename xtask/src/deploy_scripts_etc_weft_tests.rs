//! Fail-loud `/etc/weft` verify (decision 0205): the script deploy.yml runs after install.

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
}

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
    assert!(yml.contains("bash /tmp/weft-etc-weft.sh verify"), "deploy.yml must fail loud on verify");
    assert!(yml.contains("Verify /etc/weft ownership and mode"), "named verify step");
    assert!(
        !yml.contains("chown root:weft /etc/weft 2>/dev/null || true")
            || yml.contains("bash /tmp/weft-etc-weft.sh heal"),
        "must not rely only on silent top-level chown"
    );
}
