//! `tools/release/extend-sums.sh` keeps every already-listed digest when macOS CLI assets land (decision 0216).

use std::path::{Path, PathBuf};
use std::process::Command;

struct Scratch {
    dir: PathBuf,
}

impl Drop for Scratch {
    fn drop(&mut self) {
        drop(std::fs::remove_dir_all(&self.dir));
    }
}

fn scratch(name: &str) -> Scratch {
    let dir = std::env::temp_dir().join(format!("xtask-extend-sums-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    Scratch { dir }
}

fn tool(args: &[&str]) -> (String, String, bool) {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let out = Command::new("bash")
        .arg(root.join("tools/release/extend-sums.sh"))
        .args(args)
        .output()
        .expect("extend-sums.sh");
    (
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
        out.status.success(),
    )
}

fn keypair(dir: &Path) -> (PathBuf, String) {
    let pem = dir.join("signing.pem");
    assert!(
        Command::new("openssl")
            .args(["genpkey", "-algorithm", "ed25519", "-out"])
            .arg(&pem)
            .status()
            .unwrap()
            .success()
    );
    let der = Command::new("openssl")
        .args(["pkey", "-in"])
        .arg(&pem)
        .args(["-pubout", "-outform", "DER"])
        .output()
        .unwrap();
    assert!(der.status.success());
    let raw = &der.stdout[der.stdout.len() - 32..];
    let hex: String = raw.iter().map(|b| format!("{b:02x}")).collect();
    (pem, hex)
}

fn sign(sums: &Path, pem: &Path, sig: &Path) {
    assert!(
        Command::new("openssl")
            .args(["pkeyutl", "-sign", "-inkey"])
            .arg(pem)
            .args(["-rawin", "-in"])
            .arg(sums)
            .arg("-out")
            .arg(sig)
            .status()
            .unwrap()
            .success()
    );
}

#[test]
fn keeps_linux_hashes_when_macos_cli_is_added() {
    let scratch = scratch("ok");
    let (pem, public) = keypair(&scratch.dir);
    let dist = scratch.dir.join("dist");
    std::fs::create_dir_all(&dist).unwrap();
    std::fs::write(dist.join("weft-0.0.0-x86_64-unknown-linux-musl.tar.gz"), b"linux-agent").unwrap();
    std::fs::write(dist.join("install.sh"), b"install").unwrap();
    let sums = Command::new("sha256sum")
        .args(["--", "weft-0.0.0-x86_64-unknown-linux-musl.tar.gz", "install.sh"])
        .current_dir(&dist)
        .output()
        .unwrap();
    assert!(sums.status.success());
    std::fs::write(dist.join("SHA256SUMS"), &sums.stdout).unwrap();
    sign(&dist.join("SHA256SUMS"), &pem, &dist.join("SHA256SUMS.sig"));
    let before = String::from_utf8(sums.stdout).unwrap();
    let linux_line = before.lines().find(|l| l.contains("unknown-linux-musl")).unwrap().to_owned();

    std::fs::write(dist.join("weft-cli-0.0.0-aarch64-apple-darwin.tar.gz"), b"macos-cli").unwrap();
    // Rehearsal NOTES.md beside the packed files must never enter SHA256SUMS (PR #121).
    std::fs::write(dist.join("NOTES.md"), b"# notes").unwrap();
    let (out, err, ok) = tool(&[dist.to_str().unwrap(), pem.to_str().unwrap(), &public]);
    assert!(ok, "stdout={out} stderr={err}");
    let after = std::fs::read_to_string(dist.join("SHA256SUMS")).unwrap();
    assert!(after.contains(&linux_line), "linux line changed:\nbefore {linux_line}\nafter {after}");
    assert!(after.contains("weft-cli-0.0.0-aarch64-apple-darwin.tar.gz"));
    assert!(!after.contains("x86_64-apple-darwin"));
    assert!(!after.contains("NOTES.md"), "NOTES.md must not be hashed into SHA256SUMS:\n{after}");
}

#[test]
fn refuses_to_run_under_sh_when_dash_or_bashisms_break() {
    // Ubuntu runners' `/bin/sh` is dash: `<<<` (line 32) and `\xNN` are bash-only. `sh -n` parses the
    // whole script and fails on that redirection; a live `sh` run is set up past empty-dir / short-key
    // exits so it cannot succeed for the old dummy-arg reason either.
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let script = root.join("tools/release/extend-sums.sh");
    let n = Command::new("sh").args(["-n"]).arg(&script).output().expect("sh -n");
    let n_err = String::from_utf8_lossy(&n.stderr);
    assert!(
        !n.status.success()
            && (n_err.contains("redirection unexpected")
                || n_err.contains("Syntax error")
                || n_err.contains("<<<")),
        "sh -n must refuse extend-sums.sh's bashisms (exit ok={} stderr={n_err})",
        n.status.success()
    );

    let scratch = scratch("sh");
    let dist = scratch.dir.join("dist");
    std::fs::create_dir_all(&dist).unwrap();
    std::fs::write(dist.join("SHA256SUMS"), b"deadbeef  install.sh\n").unwrap();
    std::fs::write(dist.join("SHA256SUMS.sig"), b"sig").unwrap();
    let hex64 = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
    let out = Command::new("sh")
        .arg(&script)
        .args([dist.to_str().unwrap(), "missing.pem", hex64])
        .output()
        .expect("sh");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        !out.status.success(),
        "sh must not succeed on extend-sums.sh (stdout={} stderr={stderr})",
        String::from_utf8_lossy(&out.stdout),
    );
    assert!(
        !stderr.contains("SHA256SUMS is missing") && !stderr.contains("public key must be 64"),
        "failure must be past the early checks the old empty-dir/00 args hit; stderr={stderr}"
    );
}
