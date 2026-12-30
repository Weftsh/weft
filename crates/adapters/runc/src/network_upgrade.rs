//! Upgrades pasta on Ubuntu 24.04 when the archive's is too old to acknowledge TCP keep-alives (decision 0202).
//! Called from the runtime as root so an agent rollout that restarts `weft-runtime` fixes existing servers without a
//! hand reinstall — the same path as the install script's `pasta_keeps_tcp_alive`, with the same package and sums.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use weft_os::{PrivateDir, output_within};

use super::version::{SINCE, date_in, version_line};
use super::{PASTA, PASTAS, PATH};
use crate::procs::Proc;

/// How long each step of the upgrade may take: the package's download, its check and its install.
const STEP: Duration = Duration::from_secs(600);

/// Ubuntu 26.04's passt: new enough for keep-alives, depends only on libc6 (>= 2.38) as 24.04's.
pub(crate) const PACKAGE: &str = "0.0~git20260120.386b5f5-1";

/// SHA-256 of `passt_${PACKAGE}_amd64.deb` from archive.ubuntu.com.
pub(crate) const SUM_AMD64: &str = "49eaf773c120432bdf439d26d3de4d9867116580a819e6eba815b600c45b9840";

/// SHA-256 of `passt_${PACKAGE}_arm64.deb` from ports.ubuntu.com.
pub(crate) const SUM_ARM64: &str = "286241bcb83670aab48764820c4633b848c33d17ff56e20039b7ac52355930e4";

/// Where to look for tools and how to read the system, for tests that stand in their own PATH and os-release.
pub(crate) struct Host {
    pub path: String,
    pub os_release: PathBuf,
    pub arch: String,
    pub root: bool,
}

impl Host {
    /// This process on this machine.
    pub(crate) fn ambient() -> Self {
        Self {
            path: PATH.to_owned(),
            os_release: PathBuf::from("/etc/os-release"),
            arch: std::env::consts::ARCH.to_owned(),
            root: effective_uid() == Some(0),
        }
    }
}

fn effective_uid() -> Option<u32> {
    let status = fs::read_to_string("/proc/self/status").ok()?;
    status.lines().find_map(|line| {
        let rest = line.strip_prefix("Uid:")?;
        rest.split_whitespace().nth(1)?.parse().ok()
    })
}

/// When pasta is already new enough, Ok(false). When it is old on Ubuntu 24.04 and this process is root, installs the
/// pinned package and Ok(true). Live pasta processes are left alone: killing them orphans containers (decision 0207).
/// The runtime then restarts each container whose pasta still maps the replaced binary. Otherwise Err with why.
pub(crate) fn ensure(host: &Host) -> Result<bool, String> {
    let line = version_line(&host.path)?;
    if date_in(&line).is_some_and(|date| date >= SINCE) {
        return Ok(false);
    }
    if !host.root {
        return Err(too_old(&line, "this process is not root, so it cannot install pasta"));
    }
    let system = os_id_codename(&host.os_release);
    if system.as_deref() != Some("ubuntu:noble") {
        return Err(too_old(
            &line,
            &format!(
                "only Ubuntu 24.04 is upgraded automatically (this system is {})",
                system.as_deref().unwrap_or("unknown")
            ),
        ));
    }
    let (arch, mirror, sum) = match host.arch.as_str() {
        "x86_64" | "amd64" => ("amd64", "http://archive.ubuntu.com/ubuntu", SUM_AMD64),
        "aarch64" | "arm64" => ("arm64", "http://ports.ubuntu.com/ubuntu-ports", SUM_ARM64),
        other => {
            return Err(too_old(
                &line,
                &format!("Weft upgrades pasta on x86-64 and arm64 only, not {other}"),
            ));
        }
    };
    let deb = format!("passt_{PACKAGE}_{arch}.deb");
    let url = format!("{mirror}/pool/universe/p/passt/{deb}");
    tracing::info!(
        package = PACKAGE,
        "Ubuntu 24.04's pasta drops TCP keep-alives: installing Ubuntu 26.04's (decision 0202)"
    );
    install_deb(&host.path, &url, sum, &deb)?;
    let after = version_line(&host.path)?;
    if !date_in(&after).is_some_and(|date| date >= SINCE) {
        return Err(format!("pasta is still too old after installing {deb} ({after})"));
    }
    // Do not pkill pasta: that severs port forwarding while leaving container processes unreachable. Each
    // container whose pasta still maps the replaced binary is restarted by the runtime (decision 0207).
    Ok(true)
}

fn too_old(line: &str, why: &str) -> String {
    format!(
        "pasta {line} drops idle TCP connections that use SO_KEEPALIVE (~10 s after the first probe): need \
         git{SINCE} or later (decision 0202). {why}. On Ubuntu 24.04 the weft-runtime service upgrades pasta when \
         the agent moves to a release that includes this check; or, once `weft servers rotate-key` has made \
         an SSH key to add there if Weft holds none, re-run `weft servers install`, then let the \
         agent restart each app whose pasta still maps the old binary (decision 0207)"
    )
}

fn os_id_codename(path: &std::path::Path) -> Option<String> {
    let text = fs::read_to_string(path).ok()?;
    let mut id = None;
    let mut codename = None;
    for line in text.lines() {
        if let Some(rest) = line.strip_prefix("ID=") {
            id = Some(rest.trim_matches('"').to_owned());
        } else if let Some(rest) = line.strip_prefix("VERSION_CODENAME=") {
            codename = Some(rest.trim_matches('"').to_owned());
        }
    }
    Some(format!("{}:{}", id?, codename?))
}

/// Downloads, checks and installs the package, in a folder no one else on the server can open: `dpkg` reads it as root
/// after its sum was checked, so nobody may put another in its place between the two.
fn install_deb(path: &str, url: &str, sum: &str, name: &str) -> Result<(), String> {
    let dir = PrivateDir::new("weft-pasta").map_err(|e| format!("cannot make a folder for {name}: {e}"))?;
    let file = dir.join(name);
    let run = |program: &str, args: &[&std::ffi::OsStr]| {
        output_within(Command::new(program).env_clear().env("PATH", path).args(args), STEP)
    };
    let curl = run("curl", &["-fsSL".as_ref(), "-o".as_ref(), file.as_ref(), url.as_ref()])
        .map_err(|e| format!("cannot run curl: {e}"))?;
    if !curl.status.success() {
        let err = String::from_utf8_lossy(&curl.stderr);
        return Err(format!("could not download {name}: {}", err.trim()));
    }
    let sum_file = dir.join("SHA256SUMS");
    fs::write(&sum_file, format!("{sum}  {}\n", file.display()))
        .map_err(|e| format!("cannot write {name}'s sum: {e}"))?;
    let check = run("sha256sum", &["-c".as_ref(), sum_file.as_ref()])
        .map_err(|e| format!("cannot check {name}: {e}"))?;
    if !check.status.success() {
        return Err(format!("{name} did not match its sum ({sum}): refusing to install it"));
    }
    let dpkg = run("dpkg", &["-i".as_ref(), "--force-confnew".as_ref(), file.as_ref()])
        .map_err(|e| format!("cannot run dpkg: {e}"))?;
    if !dpkg.status.success() {
        let err = String::from_utf8_lossy(&dpkg.stderr);
        return Err(format!("could not install {name}: {}", err.trim()));
    }
    Ok(())
}

/// Whether this container's pasta still maps a binary the package manager has replaced: `/proc/<pid>/exe` then ends
/// with ` (deleted)`. After a pasta package upgrade the runtime restarts those containers one by one so each gets the
/// new binary, instead of a bare `pkill` that orphans every app at once (decision 0207).
pub(crate) fn pasta_binary_replaced(bundle: &Path) -> bool {
    let Some(kept) = fs::read_to_string(bundle.join(PASTA)).ok() else {
        return false;
    };
    let Some(pasta) = Proc::read(&kept).filter(|pasta| pasta.runs_as(&PASTAS)) else {
        return false;
    };
    fs::read_link(format!("/proc/{}/exe", pasta.pid))
        .is_ok_and(|exe| exe.to_string_lossy().contains("(deleted)"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    /// Host, path that records a successful dpkg, and a file pkill would write if called.
    fn stand_in(
        version: &str,
        system: &str,
        arch: &str,
        deb: Option<(&str, &str)>,
    ) -> (Host, PathBuf, PathBuf) {
        use std::sync::atomic::{AtomicU64, Ordering};
        static N: AtomicU64 = AtomicU64::new(0);
        let root = std::env::temp_dir().join(format!(
            "weft-pasta-up-{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("bin")).unwrap();
        let pasta = root.join("bin/pasta");
        fs::write(&pasta, format!("#!/bin/sh\necho 'pasta {version}'\n")).unwrap();
        fs::set_permissions(&pasta, fs::Permissions::from_mode(0o755)).unwrap();
        let os = root.join("os-release");
        let (id, code) = system.split_once(':').unwrap();
        fs::write(&os, format!("ID={id}\nVERSION_CODENAME={code}\n")).unwrap();
        let noted = root.join("installed");
        let pkill_log = root.join("pkill.log");
        fs::write(
            root.join("bin/dpkg"),
            format!(
                "#!/bin/sh\necho \"$*\" > '{}'\ncat > '{}' <<'EOF'\n#!/bin/sh\necho 'pasta 0.0~git20260120.386b5f5-1'\nEOF\nchmod 755 '{}'\n",
                noted.display(),
                pasta.display(),
                pasta.display()
            ),
        )
        .unwrap();
        fs::set_permissions(root.join("bin/dpkg"), fs::Permissions::from_mode(0o755)).unwrap();
        if let Some((name, sum)) = deb {
            let package = root.join(name);
            fs::write(&package, b"passt-deb").unwrap();
            fs::write(
                root.join("bin/curl"),
                format!(
                    "#!/bin/sh\nout=\"\"\nwhile [ $# -gt 0 ]; do\n  case \"$1\" in -o) out=\"$2\"; shift 2 ;; *) shift ;; esac\ndone\ncp '{}' \"$out\"\n",
                    package.display()
                ),
            )
            .unwrap();
            fs::write(
                root.join("bin/sha256sum"),
                format!(
                    "#!/bin/sh\n# Usage: sha256sum -c FILE — first field of FILE is the expected sum.\n\
                     [ \"$1\" = -c ] || exit 2\nread -r want _ < \"$2\"\ngot={sum}\n\
                     if [ \"$want\" = \"$got\" ]; then echo OK; exit 0; fi\necho BAD >&2; exit 1\n"
                ),
            )
            .unwrap();
        } else {
            fs::write(root.join("bin/curl"), "#!/bin/sh\necho fail >&2; exit 1\n").unwrap();
            fs::write(root.join("bin/sha256sum"), "#!/bin/sh\necho BAD >&2; exit 1\n").unwrap();
        }
        for name in ["curl", "sha256sum"] {
            fs::set_permissions(root.join("bin").join(name), fs::Permissions::from_mode(0o755)).unwrap();
        }
        // A trap: an upgrade must never call pkill (decision 0207). Writing here fails the regression.
        fs::write(
            root.join("bin/pkill"),
            format!("#!/bin/sh\necho \"$*\" >> '{}'\nexit 0\n", pkill_log.display()),
        )
        .unwrap();
        fs::set_permissions(root.join("bin/pkill"), fs::Permissions::from_mode(0o755)).unwrap();
        let host = Host {
            path: format!("{}:/usr/bin:/bin", root.join("bin").display()),
            os_release: os,
            arch: arch.to_owned(),
            root: true,
        };
        (host, noted, pkill_log)
    }

    #[test]
    fn leaves_a_new_enough_pasta_alone() {
        let (host, noted, pkill) = stand_in("0.0~git20260120.386b5f5-1", "ubuntu:noble", "x86_64", None);
        assert_eq!(ensure(&host), Ok(false));
        assert!(!noted.exists());
        assert!(!pkill.exists(), "must not pkill pasta when leaving it alone");
    }

    #[test]
    fn upgrades_ubuntu_24_04_when_root_without_killing_live_pasta() {
        let (host, noted, pkill) = stand_in(
            "0.0~git20240220.1e6f92b-1",
            "ubuntu:noble",
            "x86_64",
            Some(("passt_0.0~git20260120.386b5f5-1_amd64.deb", SUM_AMD64)),
        );
        assert_eq!(ensure(&host), Ok(true), "upgrade must succeed");
        let installed = fs::read_to_string(&noted).unwrap();
        assert!(installed.contains("passt_0.0~git20260120.386b5f5-1_amd64.deb"), "{installed}");
        assert!(!pkill.exists(), "must not pkill pasta under live containers (decision 0207)");
    }

    /// What `dpkg` is handed is in a folder made for it alone, closed to the server's other users from before its sum is
    /// checked, that is gone once it is done, whether or not the package was installed.
    #[test]
    fn installs_the_package_from_a_folder_no_one_else_can_foresee_or_open() {
        let deb = "passt_0.0~git20260120.386b5f5-1_amd64.deb";
        let foreseen = std::env::temp_dir().join(format!("weft-pasta-keepalive-{}", std::process::id()));
        fs::create_dir_all(&foreseen).unwrap();
        let old = ("0.0~git20240220.1e6f92b-1", "ubuntu:noble", "x86_64");
        let (host, noted, _) = stand_in(old.0, old.1, old.2, Some((deb, SUM_AMD64)));
        // `sha256sum` is the last to look before `dpkg`: it notes how the folder it is handed is kept.
        let check = noted.with_file_name("bin/sha256sum");
        let kept = noted.with_file_name("kept");
        let noting = format!("#!/bin/sh\nstat -c '%a %n' \"$(dirname \"$2\")\" > '{}'\n", kept.display());
        fs::write(&check, noting).unwrap();
        assert_eq!(ensure(&host), Ok(true));
        let kept = fs::read_to_string(&kept).unwrap();
        let (mode, folder) = kept.trim().split_once(' ').unwrap();
        assert_eq!(mode, "700", "{kept}");
        assert_ne!(Path::new(folder), foreseen);
        assert!(!Path::new(folder).exists(), "gone once the package is in");
        assert!(fs::read_dir(&foreseen).unwrap().next().is_none(), "nothing went where another could wait");
        fs::remove_dir(&foreseen).unwrap();
    }

    #[test]
    fn refuses_when_not_root() {
        let (mut host, noted, _) = stand_in("0.0~git20240220.1e6f92b-1", "ubuntu:noble", "x86_64", None);
        host.root = false;
        let err = ensure(&host).unwrap_err();
        assert!(err.contains("not root"), "{err}");
        let (key, install) = (err.find("`weft servers rotate-key`"), err.find("`weft servers install`"));
        assert!(key.is_some() && key < install, "an install needs a key Weft may have given up: {err}");
        assert!(!noted.exists());
    }

    #[test]
    fn refuses_a_bad_sum() {
        let (host, noted, pkill) = stand_in(
            "0.0~git20240220.1e6f92b-1",
            "ubuntu:noble",
            "x86_64",
            Some(("passt_0.0~git20260120.386b5f5-1_amd64.deb", &"0".repeat(64))),
        );
        let err = ensure(&host).unwrap_err();
        assert!(err.contains("did not match its sum"), "{err}");
        assert!(!noted.exists());
        assert!(!pkill.exists());
    }

    /// A live pasta-shaped process must survive `ensure`: the v0.1.8 outage killed every pasta under running
    /// containers with `pkill -x pasta`, leaving apps unreachable (decision 0207).
    #[test]
    fn upgrading_pasta_leaves_a_live_pasta_process_running() {
        use std::process::{Command, Stdio};
        use std::sync::atomic::{AtomicU64, Ordering};
        static N: AtomicU64 = AtomicU64::new(0);
        let root = std::env::temp_dir().join(format!(
            "weft-pasta-live-{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("bin")).unwrap();
        // A real binary named `pasta` so `/proc/<pid>/stat` reports that name (a shebang would show `sh`).
        // Do not copy `/bin/sleep`: on Ubuntu 26.04 it is rust coreutils' multicall binary, which exits when
        // argv[0] is not a known applet. Bash (or dash) keeps running under the copied name.
        let pasta_bin = root.join("bin/pasta");
        let shell = ["/bin/bash", "/bin/sh"].iter().copied().find(|p| Path::new(p).is_file()).unwrap();
        fs::copy(shell, &pasta_bin).unwrap();
        fs::set_permissions(&pasta_bin, fs::Permissions::from_mode(0o755)).unwrap();
        let mut child = Command::new(&pasta_bin)
            .args(["-c", "while :; do sleep 60; done"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let pid = child.id();
        let bundle = root.join("bundle");
        fs::create_dir_all(&bundle).unwrap();
        let proc = Proc::now(pid).expect("pasta process");
        fs::write(bundle.join(PASTA), proc.kept()).unwrap();
        assert!(proc.runs_as(&PASTAS), "stand-in must look like pasta");
        assert!(!pasta_binary_replaced(&bundle));

        let (host, _noted, pkill) = stand_in(
            "0.0~git20240220.1e6f92b-1",
            "ubuntu:noble",
            "x86_64",
            Some(("passt_0.0~git20260120.386b5f5-1_amd64.deb", SUM_AMD64)),
        );
        assert_eq!(ensure(&host), Ok(true));
        assert!(!pkill.exists(), "ensure must not call pkill");
        assert!(proc.runs_as(&PASTAS), "live pasta must still run after the package upgrade");
        assert!(matches!(child.try_wait(), Ok(None)), "child must not have been killed");

        // Replacing the on-disk binary while it runs (rename, not in-place write: ETXTBSY) marks
        // /proc/<pid>/exe as (deleted).
        let replacement = root.join("bin/pasta.new");
        fs::write(&replacement, b"replaced").unwrap();
        fs::rename(&replacement, &pasta_bin).unwrap();
        assert!(
            pasta_binary_replaced(&bundle),
            "a replaced binary must be visible so the runtime can restart that container alone"
        );
        let _ = child.kill();
        let _ = child.wait();
        let _ = fs::remove_dir_all(&root);
    }
}
