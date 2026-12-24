//! What each public name tells a browser to guard, once each (#274): `verify-live.sh`'s own check, asked of the real
//! Caddy with the repository's Caddyfile and a control plane that says its share of it too. So what the live names are
//! held to after a deploy is what the Caddyfile sends, and a header gone from it fails here first.

use std::path::Path;
use std::process::{Command, Output};

use super::super::VERIFY_LIVE;
use super::super::sandbox::{repo_root, temp_dir, write_executable};
use super::{Front, NAMES, caddyfile, control_plane};

/// `verify-live.sh`'s check of every name's headers, its requests led to `front`.
fn guarded(front: &Front) -> Output {
    let dir = temp_dir("headers");
    let curl = String::from_utf8(Command::new("which").arg("curl").output().expect("which").stdout).unwrap();
    let to: String =
        NAMES.iter().map(|(name, _)| format!("--connect-to {name}:443:{}:4443 ", front.address)).collect();
    write_executable(
        &dir.join("curl"),
        &format!("#!/bin/bash\nexec {} -k --noproxy '*' {to}\"$@\"\n", curl.trim()),
    );
    let out = run(&dir, "check_every_guard");
    let _ = std::fs::remove_dir_all(&dir);
    out
}

/// Runs `call` with the script's functions, and with the `curl` in `dir`.
fn run(dir: &Path, call: &str) -> Output {
    let script = format!(
        "set -euo pipefail; tmp_dir=$DIR; RETRIES=2; SLEEP_SECS=0\n\
         SITE_URL=https://weft.sh APP_URL=https://app.weft.sh MCP_URL=https://mcp.weft.sh\n\
         eval \"$(sed -n '/^[a-z0-9_]*() {{/,/^}}/p' \"$SCRIPT\")\"\n{call}"
    );
    Command::new("bash")
        .args(["-c", &script])
        .env("PATH", format!("{}:{}", dir.display(), std::env::var("PATH").unwrap_or_default()))
        .env("DIR", dir)
        .env("SCRIPT", repo_root().join(VERIFY_LIVE))
        .output()
        .expect("run bash")
}

#[test]
fn each_name_sends_each_header_it_should_once() {
    let front = Front::start(&caddyfile());
    let _arrived = control_plane(&front, true);
    let out = guarded(&front);
    assert!(out.status.success(), "{out:?}");
}

/// `was`, a Caddyfile that is not ours, is told by the name of the `header` it gets wrong.
fn is_told(was: &str, header: &str) {
    assert_ne!(was, caddyfile());
    let front = Front::start(was);
    let _arrived = control_plane(&front, true);
    let out = guarded(&front);
    let said = String::from_utf8_lossy(&out.stderr).to_lowercase();
    assert!(!out.status.success() && said.contains(header), "{header}: {out:?}");
}

/// As it was: what the control plane says was said again. A test of its own, as is the next: a Mac has one address.
#[test]
fn a_header_sent_twice_is_told() {
    let twice = caddyfile().replace("header_down -Strict-Transport-Security", "header_down -X-Nothing");
    is_told(&twice, "strict-transport-security");
}

/// As it was: weft.sh said nothing of frames.
#[test]
fn a_header_that_is_gone_is_told() {
    let ours = caddyfile();
    let gone: Vec<&str> = ours.lines().filter(|line| !line.contains("Content-Security-Policy")).collect();
    is_told(&gone.join("\n"), "content-security-policy");
}
