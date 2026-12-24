//! What each public name tells a browser to guard, once each (#274): `verify-live.sh`'s own check, asked of the real
//! Caddy with the repository's Caddyfile and a control plane that says its share of it too. So what the live names are
//! held to after a deploy is what the Caddyfile sends, and a header gone from it fails here first.

use crate::test_programs::program;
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
    program("bash")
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

/// What weft.sh answers a browser that reads gzip at `path`: its headers, and how many bytes came.
fn packed(front: &Front, path: &str) -> (String, usize) {
    let out = Command::new("curl")
        .args(["-sk", "--noproxy", "*", "--max-time", "60", "-i", "-H", "Accept-Encoding: gzip"])
        .args(["--resolve", &format!("weft.sh:4443:{}", front.address)])
        .arg(format!("https://weft.sh:4443{path}"))
        .output()
        .expect("run curl")
        .stdout;
    let end = out.windows(4).position(|at| at == b"\r\n\r\n").expect("an end to the headers");
    (String::from_utf8_lossy(&out[..end]).to_lowercase(), out.len() - end - 4)
}

/// weft.sh sent its pages as they are, the home page in 42 kB: a page and the page for an address with none are packed.
#[test]
fn a_page_of_the_site_is_sent_compressed() {
    let site = temp_dir("site");
    let page = "<p>Weft is the thread carried across the warp.</p>\n".repeat(200);
    for name in ["index.html", "404.html"] {
        std::fs::write(site.join(name), &page).expect("write a page");
    }
    let front = Front::start(&caddyfile().replace("/var/www/weft-site", &site.display().to_string()));
    for (path, status) in [("/", "200"), ("/no-such-page", "404")] {
        let (headers, bytes) = packed(&front, path);
        assert!(headers.contains(status) && headers.contains("content-encoding: gzip"), "{path}: {headers}");
        assert!(headers.contains("vary: accept-encoding"), "{path}: {headers}");
        assert!(bytes < page.len() / 2, "{path}: {bytes} bytes of {}", page.len());
    }
    let _ = std::fs::remove_dir_all(&site);
}
