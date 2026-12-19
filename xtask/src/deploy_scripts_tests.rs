use std::io::{Read, Write};
use std::net::TcpListener;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;

use super::shape;

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
}

fn temp_dir(label: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "weft-deploy-test-{label}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).expect("clock").as_nanos()
    ));
    std::fs::create_dir_all(&dir).expect("create temp dir");
    dir
}

fn write_executable(path: &Path, contents: &str) {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).expect("create parent");
    }
    std::fs::write(path, contents).expect("write script");
    let mut perms = std::fs::metadata(path).expect("metadata").permissions();
    perms.set_mode(0o755);
    std::fs::set_permissions(path, perms).expect("chmod");
}

struct HealthServer {
    url: String,
    stop: Arc<AtomicBool>,
    handle: Option<thread::JoinHandle<()>>,
}

impl HealthServer {
    fn start(status_line: &'static str) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind health server");
        listener.set_nonblocking(true).expect("nonblocking");
        let port = listener.local_addr().expect("local addr").port();
        let stop = Arc::new(AtomicBool::new(false));
        let stop_flag = Arc::clone(&stop);
        let handle = thread::spawn(move || {
            while !stop_flag.load(Ordering::Relaxed) {
                match listener.accept() {
                    Ok((mut stream, _)) => {
                        let mut buf = [0u8; 512];
                        let _ = stream.read(&mut buf);
                        let body = if status_line.starts_with("200") { "ok" } else { "err" };
                        let resp = format!(
                            "HTTP/1.1 {status_line}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                            body.len()
                        );
                        let _ = stream.write_all(resp.as_bytes());
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        thread::sleep(std::time::Duration::from_millis(10));
                    }
                    Err(_) => break,
                }
            }
        });
        Self { url: format!("http://127.0.0.1:{port}/healthz"), stop, handle: Some(handle) }
    }
}

impl Drop for HealthServer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

struct Sandbox {
    root: PathBuf,
    stage: PathBuf,
    bin: PathBuf,
    dash: PathBuf,
    site: PathBuf,
    keep: PathBuf,
    record: PathBuf,
    shim_bin: PathBuf,
}

impl Sandbox {
    fn new(label: &str) -> Self {
        let root = temp_dir(label);
        let stage = root.join("stage");
        let live = root.join("live");
        let bin = live.join("weft-control-plane");
        let dash = live.join("dashboard");
        let site = live.join("site");
        let keep = root.join("state/previous");
        let record = root.join("state/deployed");
        let shim_bin = root.join("shims");

        std::fs::create_dir_all(&stage).expect("stage");
        std::fs::create_dir_all(&dash).expect("dash");
        std::fs::create_dir_all(&site).expect("site");
        std::fs::create_dir_all(&shim_bin).expect("shims");

        write_executable(&bin, "#!/bin/sh\necho old-bin\n");
        std::fs::write(dash.join("index.html"), "old-dash").expect("old dash");
        std::fs::write(site.join("index.html"), "old-site").expect("old site");

        write_executable(&shim_bin.join("systemctl"), "#!/bin/sh\nexit 0\n");
        write_executable(&shim_bin.join("journalctl"), "#!/bin/sh\nexit 0\n");

        // Build deploy.tgz containing new artifacts.
        let pkg = root.join("pkg");
        std::fs::create_dir_all(pkg.join("dashboard")).expect("pkg dash");
        std::fs::create_dir_all(pkg.join("site")).expect("pkg site");
        write_executable(&pkg.join("weft-control-plane"), "#!/bin/sh\necho new-bin\n");
        std::fs::write(pkg.join("dashboard/index.html"), "new-dash").expect("new dash");
        std::fs::write(pkg.join("site/index.html"), "new-site").expect("new site");

        let tar_status = Command::new("tar")
            .args([
                "-C",
                pkg.to_str().expect("utf8"),
                "-czf",
                stage.join("deploy.tgz").to_str().expect("utf8"),
                ".",
            ])
            .status()
            .expect("tar");
        assert!(tar_status.success(), "tar failed");

        let sha =
            Command::new("sha256sum").arg("deploy.tgz").current_dir(&stage).output().expect("sha256sum");
        assert!(sha.status.success(), "sha256sum failed");
        std::fs::write(stage.join("deploy.tgz.sha256"), sha.stdout).expect("write sha256");

        Self { root, stage, bin, dash, site, keep, record, shim_bin }
    }

    fn run_install(&self, health_url: &str, commit: &str) -> Output {
        let script = repo_root().join(".github/deploy/install.sh");
        let path_env = format!("{}:{}", self.shim_bin.display(), std::env::var("PATH").unwrap_or_default());
        Command::new("bash")
            .arg(&script)
            .arg(&self.stage)
            .arg(commit)
            .env("PATH", path_env)
            .env("WEFT_DEPLOY_BIN", &self.bin)
            .env("WEFT_DEPLOY_DASH", &self.dash)
            .env("WEFT_DEPLOY_SITE", &self.site)
            .env("WEFT_DEPLOY_KEEP", &self.keep)
            .env("WEFT_DEPLOY_RECORD", &self.record)
            .env("WEFT_DEPLOY_HEALTH_URL", health_url)
            .env("WEFT_DEPLOY_HEALTH_TRIES", "2")
            .env("WEFT_DEPLOY_HEALTH_SLEEP", "0")
            .env("WEFT_DEPLOY_OWNER", "")
            .output()
            .expect("run install.sh")
    }
}

impl Drop for Sandbox {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

#[test]
fn deploy_scripts_pass_bash_syntax_check() {
    assert_eq!(shape(&repo_root()), Vec::<String>::new());
}

#[test]
fn install_rejects_bad_checksum_without_touching_live_files() {
    let box_env = Sandbox::new("bad-sha");
    std::fs::write(
        box_env.stage.join("deploy.tgz.sha256"),
        "0000000000000000000000000000000000000000000000000000000000000000  deploy.tgz\n",
    )
    .expect("corrupt sha");

    let out = box_env.run_install("http://127.0.0.1:1/healthz", "deadbeef");
    assert!(!out.status.success(), "expected checksum mismatch to fail");
    assert_eq!(std::fs::read_to_string(box_env.site.join("index.html")).expect("site"), "old-site");
    assert_eq!(std::fs::read_to_string(box_env.dash.join("index.html")).expect("dash"), "old-dash");
    assert!(!box_env.record.exists(), "deployed record must not be written on checksum failure");
}

#[test]
fn install_swaps_atomically_and_records_commit_when_healthy() {
    let box_env = Sandbox::new("healthy");
    let health = HealthServer::start("200 OK");

    let out = box_env.run_install(&health.url, "abc12345");
    assert!(
        out.status.success(),
        "expected healthy install to succeed: stderr={}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(std::fs::read_to_string(box_env.site.join("index.html")).expect("site"), "new-site");
    assert_eq!(std::fs::read_to_string(box_env.dash.join("index.html")).expect("dash"), "new-dash");
    assert!(std::fs::read_to_string(&box_env.bin).expect("bin").contains("new-bin"));
    let recorded = std::fs::read_to_string(&box_env.record).expect("record");
    assert!(recorded.trim().ends_with(" abc12345"), "unexpected record: {recorded}");
    assert!(!box_env.stage.exists(), "staging dir should be removed after healthy deploy");
}

#[test]
fn install_rolls_back_to_previous_deploy_when_unhealthy() {
    let box_env = Sandbox::new("rollback");
    let health = HealthServer::start("500 Internal Server Error");

    let out = box_env.run_install(&health.url, "badc0ffe");
    assert!(!out.status.success(), "expected unhealthy install to fail and roll back");
    assert_eq!(std::fs::read_to_string(box_env.site.join("index.html")).expect("site"), "old-site");
    assert_eq!(std::fs::read_to_string(box_env.dash.join("index.html")).expect("dash"), "old-dash");
    assert!(std::fs::read_to_string(&box_env.bin).expect("bin").contains("old-bin"));
    assert!(!box_env.record.exists(), "deployed record must not be written when rolled back");
}
