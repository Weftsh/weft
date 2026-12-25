//! Shared install.sh harness for deploy script tests: a temp tree, PATH shims, and a health server.

use crate::test_programs::program;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;

pub(super) fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
}

pub(super) fn temp_dir(label: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "weft-deploy-test-{label}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).expect("clock").as_nanos()
    ));
    std::fs::create_dir_all(&dir).expect("create temp dir");
    dir
}

pub(super) fn write_executable(path: &Path, contents: &str) {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).expect("create parent");
    }
    std::fs::write(path, contents).expect("write script");
    let mut perms = std::fs::metadata(path).expect("metadata").permissions();
    perms.set_mode(0o755);
    std::fs::set_permissions(path, perms).expect("chmod");
}

pub(super) struct HealthServer {
    pub(super) url: String,
    stop: Arc<AtomicBool>,
    handle: Option<thread::JoinHandle<()>>,
}

impl HealthServer {
    pub(super) fn start(status_line: &'static str) -> Self {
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

pub(super) struct Sandbox {
    pub(super) root: PathBuf,
    pub(super) stage: PathBuf,
    pub(super) bin: PathBuf,
    pub(super) dash: PathBuf,
    pub(super) site: PathBuf,
    pub(super) keep: PathBuf,
    pub(super) record: PathBuf,
    pub(super) caddyfile: PathBuf,
    pub(super) settings: PathBuf,
    pub(super) etc_weft: PathBuf,
    pub(super) shim_bin: PathBuf,
    pub(super) caddy_log: PathBuf,
    pub(super) systemctl_log: PathBuf,
    pub(super) heal_log: PathBuf,
    /// The folder of the front door's files, which is not there yet, and what nginx says, for root alone.
    pub(super) front_door: PathBuf,
    pub(super) nginx_log: PathBuf,
    with_caddy: bool,
}

impl Sandbox {
    pub(super) fn new(label: &str) -> Self {
        Self::build(label, false, false)
    }

    pub(super) fn with_caddy(label: &str) -> Self {
        Self::build(label, true, false)
    }

    /// One whose deploy holds a `control-plane.public.env`.
    pub(super) fn with_settings(label: &str) -> Self {
        Self::build(label, false, true)
    }

    fn build(label: &str, with_caddy: bool, with_settings: bool) -> Self {
        let root = temp_dir(label);
        let stage = root.join("stage");
        let live = root.join("live");
        let bin = live.join("weft-control-plane");
        let dash = live.join("dashboard");
        let site = live.join("site");
        let keep = root.join("state/previous");
        let record = root.join("state/deployed");
        let caddyfile = live.join("etc/caddy/Caddyfile");
        let settings = live.join("etc/systemd/system/weft-control-plane.service.d/deploy.env");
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
        pack_deploy_tgz(&root, &stage, with_caddy, with_settings);

        Self {
            stage,
            bin,
            dash,
            site,
            keep,
            record,
            caddyfile,
            settings,
            etc_weft,
            shim_bin,
            caddy_log,
            systemctl_log,
            heal_log,
            front_door: live.join("etc/nginx/weft"),
            nginx_log: root.join("state/nginx.log"),
            with_caddy,
            root,
        }
    }

    /// Adds a file to what is deployed.
    pub(super) fn pack(&self, rel: &str, contents: &str) {
        let file = self.root.join("pkg").join(rel);
        std::fs::create_dir_all(file.parent().expect("a folder")).expect("mkdir");
        std::fs::write(file, contents).expect("write");
        pack_tgz(&self.root.join("pkg"), &self.stage);
    }

    pub(super) fn run_install(&self, health_url: &str, commit: &str) -> Output {
        let script = repo_root().join(".github/deploy/install.sh");
        let mut cmd = self.bash(&script);
        cmd.arg(&self.stage).arg(commit).env("WEFT_DEPLOY_HEALTH_URL", health_url);
        cmd.output().expect("run install.sh")
    }

    /// A deploy script on this server and no other: every path and program it may touch is the sandbox's.
    pub(super) fn bash(&self, script: &Path) -> Command {
        let path_env = format!("{}:{}", self.shim_bin.display(), std::env::var("PATH").unwrap_or_default());
        let mut cmd = program("bash");
        cmd.arg(script)
            .env("PATH", path_env)
            .env("WEFT_DEPLOY_BIN", &self.bin)
            .env("WEFT_DEPLOY_DASH", &self.dash)
            .env("WEFT_DEPLOY_SITE", &self.site)
            .env("WEFT_DEPLOY_KEEP", &self.keep)
            .env("WEFT_DEPLOY_RECORD", &self.record)
            .env("WEFT_DEPLOY_ETC_WEFT", &self.etc_weft)
            .env("WEFT_DEPLOY_SETTINGS", &self.settings)
            // Unit tests shim chown; skip the fail-loud owner check (covered in etc_weft_tests).
            .env("WEFT_DEPLOY_SKIP_ETC_WEFT_VERIFY", "1")
            .env("WEFT_DEPLOY_HEALTH_TRIES", "2")
            .env("WEFT_DEPLOY_HEALTH_SLEEP", "0")
            .env("WEFT_DEPLOY_OWNER", "")
            .env("WEFT_DEPLOY_NGINX", self.shim_bin.join("nginx"))
            .env("WEFT_DEPLOY_NGINX_DIR", &self.front_door)
            .env("WEFT_DEPLOY_NGINX_LOG", &self.nginx_log)
            .env("WEFT_DEPLOY_SYSTEMCTL", self.shim_bin.join("systemctl"));
        if self.with_caddy {
            cmd.env("WEFT_DEPLOY_CADDYFILE", &self.caddyfile)
                .env("WEFT_DEPLOY_CADDY_BIN", self.shim_bin.join("caddy"));
        }
        cmd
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

fn pack_deploy_tgz(root: &Path, stage: &Path, with_caddy: bool, with_settings: bool) {
    let pkg = root.join("pkg");
    std::fs::create_dir_all(pkg.join("dashboard")).expect("pkg dash");
    std::fs::create_dir_all(pkg.join("site")).expect("pkg site");
    write_executable(&pkg.join("weft-control-plane"), "#!/bin/sh\necho new-bin\n");
    std::fs::write(pkg.join("dashboard/index.html"), "new-dash").expect("new dash");
    std::fs::write(pkg.join("site/index.html"), "new-site").expect("new site");
    if with_caddy {
        std::fs::write(pkg.join("Caddyfile"), "new-caddy\n").expect("new caddy");
    }
    if with_settings {
        std::fs::write(pkg.join("control-plane.public.env"), "new-settings\n").expect("new settings");
    }
    pack_tgz(&pkg, stage);
}

fn pack_tgz(pkg: &Path, stage: &Path) {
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
