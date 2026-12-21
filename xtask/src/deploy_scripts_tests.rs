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
    caddyfile: PathBuf,
    etc_weft: PathBuf,
    shim_bin: PathBuf,
    caddy_log: PathBuf,
    systemctl_log: PathBuf,
    heal_log: PathBuf,
    with_caddy: bool,
}

impl Sandbox {
    fn new(label: &str) -> Self {
        Self::build(label, false)
    }

    fn with_caddy(label: &str) -> Self {
        Self::build(label, true)
    }

    fn build(label: &str, with_caddy: bool) -> Self {
        let root = temp_dir(label);
        let stage = root.join("stage");
        let live = root.join("live");
        let bin = live.join("weft-control-plane");
        let dash = live.join("dashboard");
        let site = live.join("site");
        let keep = root.join("state/previous");
        let record = root.join("state/deployed");
        let caddyfile = live.join("etc/caddy/Caddyfile");
        let shim_bin = root.join("shims");
        let caddy_log = root.join("caddy.log");
        let systemctl_log = root.join("systemctl.log");
        let heal_log = root.join("heal.log");
        let etc_weft = live.join("etc/weft");

        for path in [&stage, &dash, &site, &shim_bin, &etc_weft] {
            std::fs::create_dir_all(path).expect("mkdir");
        }
        std::fs::create_dir_all(caddyfile.parent().expect("caddy parent")).expect("caddy dir");
        std::fs::create_dir_all(record.parent().expect("record parent")).expect("record dir");
        // Prior weft-uninstall left /etc/weft as root:root (decision 0205).
        std::fs::write(etc_weft.join("control-plane.env"), "WEFT_LISTEN=0.0.0.0:4700\n").expect("cp env");
        std::fs::write(etc_weft.join("github-app.pem"), "not-a-real-key\n").expect("app key");
        write_executable(&bin, "#!/bin/sh\necho old-bin\n");
        std::fs::write(dash.join("index.html"), "old-dash").expect("old dash");
        std::fs::write(site.join("index.html"), "old-site").expect("old site");
        std::fs::write(&caddyfile, "old-caddy\n").expect("old caddy");
        std::fs::write(&record, "20200101T000000Z oldcommit\n").expect("old deployed");
        write_deploy_shims(&shim_bin, &caddy_log, &systemctl_log, &heal_log);
        pack_deploy_tgz(&root, &stage, with_caddy);

        Self {
            root,
            stage,
            bin,
            dash,
            site,
            keep,
            record,
            caddyfile,
            etc_weft,
            shim_bin,
            caddy_log,
            systemctl_log,
            heal_log,
            with_caddy,
        }
    }

    fn run_install(&self, health_url: &str, commit: &str) -> Output {
        let script = repo_root().join(".github/deploy/install.sh");
        let path_env = format!("{}:{}", self.shim_bin.display(), std::env::var("PATH").unwrap_or_default());
        let mut cmd = Command::new("bash");
        cmd.arg(&script)
            .arg(&self.stage)
            .arg(commit)
            .env("PATH", path_env)
            .env("WEFT_DEPLOY_BIN", &self.bin)
            .env("WEFT_DEPLOY_DASH", &self.dash)
            .env("WEFT_DEPLOY_SITE", &self.site)
            .env("WEFT_DEPLOY_KEEP", &self.keep)
            .env("WEFT_DEPLOY_RECORD", &self.record)
            .env("WEFT_DEPLOY_ETC_WEFT", &self.etc_weft)
            // Unit tests shim chown; skip the fail-loud owner check (covered in etc_weft_tests).
            .env("WEFT_DEPLOY_SKIP_ETC_WEFT_VERIFY", "1")
            .env("WEFT_DEPLOY_HEALTH_URL", health_url)
            .env("WEFT_DEPLOY_HEALTH_TRIES", "2")
            .env("WEFT_DEPLOY_HEALTH_SLEEP", "0")
            .env("WEFT_DEPLOY_OWNER", "")
            .env("WEFT_DEPLOY_SYSTEMCTL", self.shim_bin.join("systemctl"));
        if self.with_caddy {
            cmd.env("WEFT_DEPLOY_CADDYFILE", &self.caddyfile)
                .env("WEFT_DEPLOY_CADDY_BIN", self.shim_bin.join("caddy"));
        }
        cmd.output().expect("run install.sh")
    }
}

impl Drop for Sandbox {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

fn write_deploy_shims(shim_bin: &Path, caddy_log: &Path, systemctl_log: &Path, heal_log: &Path) {
    let caddy_log = caddy_log.display();
    write_executable(
        &shim_bin.join("caddy"),
        &format!(
            "#!/bin/sh\necho \"$*\" >> '{caddy_log}'\nif [ \"$1\" = validate ]; then exit 0; fi\nexit 0\n"
        ),
    );
    let systemctl_log = systemctl_log.display();
    let heal_log_for_systemctl = heal_log.display();
    write_executable(
        &shim_bin.join("systemctl"),
        &format!(
            "#!/bin/sh\necho \"$*\" >> '{systemctl_log}'\nif [ \"$1\" = restart ]; then echo \"systemctl $*\" >> '{heal_log_for_systemctl}'; fi\nexit 0\n"
        ),
    );
    write_executable(&shim_bin.join("journalctl"), "#!/bin/sh\nexit 0\n");
    write_executable(
        &shim_bin.join("getent"),
        "#!/bin/sh\n[ \"$1\" = group ] && [ \"$2\" = weft ] && exit 0\nexit 2\n",
    );
    let heal_log = heal_log.display();
    write_executable(
        &shim_bin.join("chown"),
        &format!("#!/bin/sh\necho \"chown $*\" >> '{heal_log}'\nexit 0\n"),
    );
    write_executable(
        &shim_bin.join("chmod"),
        &format!("#!/bin/sh\necho \"chmod $*\" >> '{heal_log}'\nexec /bin/chmod \"$@\"\n"),
    );
}

fn pack_deploy_tgz(root: &Path, stage: &Path, with_caddy: bool) {
    let pkg = root.join("pkg");
    std::fs::create_dir_all(pkg.join("dashboard")).expect("pkg dash");
    std::fs::create_dir_all(pkg.join("site")).expect("pkg site");
    write_executable(&pkg.join("weft-control-plane"), "#!/bin/sh\necho new-bin\n");
    std::fs::write(pkg.join("dashboard/index.html"), "new-dash").expect("new dash");
    std::fs::write(pkg.join("site/index.html"), "new-site").expect("new site");
    if with_caddy {
        std::fs::write(pkg.join("Caddyfile"), "new-caddy\n").expect("new caddy");
    }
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
    let sha = Command::new("sha256sum").arg("deploy.tgz").current_dir(stage).output().expect("sha256sum");
    assert!(sha.status.success(), "sha256sum failed");
    std::fs::write(stage.join("deploy.tgz.sha256"), sha.stdout).expect("write sha256");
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
    assert_eq!(
        std::fs::read_to_string(&box_env.record).expect("record"),
        "20200101T000000Z oldcommit\n",
        "deployed record must stay untouched on checksum failure"
    );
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

#[test]
fn install_rolls_back_to_previous_deploy_when_unhealthy() {
    let box_env = Sandbox::new("rollback");
    let health = HealthServer::start("500 Internal Server Error");

    let out = box_env.run_install(&health.url, "badc0ffe");
    assert!(!out.status.success(), "expected unhealthy install to fail and roll back");
    assert_eq!(std::fs::read_to_string(box_env.site.join("index.html")).expect("site"), "old-site");
    assert_eq!(std::fs::read_to_string(box_env.dash.join("index.html")).expect("dash"), "old-dash");
    assert!(std::fs::read_to_string(&box_env.bin).expect("bin").contains("old-bin"));
    assert_eq!(
        std::fs::read_to_string(&box_env.record).expect("record"),
        "20200101T000000Z oldcommit\n",
        "deployed marker must be restored on rollback"
    );
}

#[test]
fn install_validates_installs_and_reloads_caddyfile_when_packed() {
    let box_env = Sandbox::with_caddy("caddy-healthy");
    let health = HealthServer::start("200 OK");

    let out = box_env.run_install(&health.url, "caddycafe");
    assert!(
        out.status.success(),
        "expected healthy caddy install: stderr={} stdout={}",
        String::from_utf8_lossy(&out.stderr),
        String::from_utf8_lossy(&out.stdout)
    );
    assert_eq!(std::fs::read_to_string(&box_env.caddyfile).expect("caddy"), "new-caddy\n");
    let caddy_log = std::fs::read_to_string(&box_env.caddy_log).expect("caddy log");
    assert!(
        caddy_log.contains("validate --config") && caddy_log.contains("--adapter caddyfile"),
        "caddy validate missing: {caddy_log}"
    );
    let systemctl_log = std::fs::read_to_string(&box_env.systemctl_log).expect("systemctl log");
    assert!(systemctl_log.contains("reload caddy"), "caddy reload missing: {systemctl_log}");
    let recorded = std::fs::read_to_string(&box_env.record).expect("record");
    assert!(recorded.trim().ends_with(" caddycafe"), "unexpected record: {recorded}");
}

#[test]
fn install_rolls_back_caddyfile_and_deployed_marker_when_unhealthy() {
    let box_env = Sandbox::with_caddy("caddy-rollback");
    let health = HealthServer::start("500 Internal Server Error");

    let out = box_env.run_install(&health.url, "deadcadd");
    assert!(!out.status.success(), "expected unhealthy caddy install to roll back");
    assert_eq!(std::fs::read_to_string(&box_env.caddyfile).expect("caddy"), "old-caddy\n");
    assert_eq!(std::fs::read_to_string(&box_env.record).expect("record"), "20200101T000000Z oldcommit\n");
    assert_eq!(std::fs::read_to_string(box_env.site.join("index.html")).expect("site"), "old-site");
    let systemctl_log = std::fs::read_to_string(&box_env.systemctl_log).expect("systemctl log");
    let reloads = systemctl_log.lines().filter(|line| *line == "reload caddy").count();
    assert!(reloads >= 2, "expected install + rollback reloads, got {reloads}: {systemctl_log}");
}

#[test]
fn install_refuses_invalid_caddyfile_before_swapping_live_files() {
    let box_env = Sandbox::with_caddy("caddy-invalid");
    // Replace the caddy shim with one that fails validate.
    write_executable(&box_env.shim_bin.join("caddy"), "#!/bin/sh\necho 'bad config' >&2\nexit 1\n");
    let health = HealthServer::start("200 OK");

    let out = box_env.run_install(&health.url, "badcfg01");
    assert!(!out.status.success(), "expected caddy validate failure to abort");
    assert_eq!(std::fs::read_to_string(box_env.site.join("index.html")).expect("site"), "old-site");
    assert_eq!(std::fs::read_to_string(&box_env.caddyfile).expect("caddy"), "old-caddy\n");
    assert_eq!(std::fs::read_to_string(&box_env.record).expect("record"), "20200101T000000Z oldcommit\n");
}
