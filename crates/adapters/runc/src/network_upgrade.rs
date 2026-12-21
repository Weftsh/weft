//! Upgrades pasta on Ubuntu 24.04 when the archive's is too old to acknowledge TCP keep-alives (decision 0200).
//! Called from the runtime as root so an agent rollout that restarts `weft-runtime` fixes existing servers without a
//! hand reinstall — the same path as the install script's `pasta_keeps_tcp_alive`, with the same package and sums.

use std::fs;
use std::path::PathBuf;
use std::process::Command;

use super::version::{SINCE, date_in, version_line};
use super::{PASTAS, PATH};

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

/// When pasta is already new enough, Ok. When it is old on Ubuntu 24.04 and this process is root, installs the pinned
/// package, ends pasta processes still running the old binary, and Ok. Otherwise Err with why.
pub(crate) fn ensure(host: &Host) -> Result<(), String> {
    let line = version_line(&host.path)?;
    if date_in(&line).is_some_and(|date| date >= SINCE) {
        return Ok(());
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
    eprintln!(
        "Ubuntu 24.04's pasta drops TCP keep-alives: installing Ubuntu 26.04's {PACKAGE} (decision 0200)"
    );
    install_deb(&host.path, &url, sum, &deb)?;
    let after = version_line(&host.path)?;
    if !date_in(&after).is_some_and(|date| date >= SINCE) {
        return Err(format!("pasta is still too old after installing {deb} ({after})"));
    }
    // Apps keep the pasta process they already have until it ends; end those so the agent starts them again.
    end_running_pastas(&host.path);
    Ok(())
}

fn too_old(line: &str, why: &str) -> String {
    format!(
        "pasta {line} drops idle TCP connections that use SO_KEEPALIVE (~10 s after the first probe): need \
         git{SINCE} or later (decision 0200). {why}. On Ubuntu 24.04 the weft-runtime service upgrades pasta when \
         the agent moves to a release that includes this check; or re-run `weft servers install`, then restart each \
         app (or `pkill -x pasta; pkill -x pasta.avx2`)"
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

fn install_deb(path: &str, url: &str, sum: &str, name: &str) -> Result<(), String> {
    let dir = tempfile_dir().map_err(|e| format!("cannot make a folder for {name}: {e}"))?;
    let file = dir.join(name);
    let curl = Command::new("curl")
        .env_clear()
        .env("PATH", path)
        .args(["-fsSL", "-o"])
        .arg(&file)
        .arg(url)
        .output()
        .map_err(|e| format!("cannot run curl: {e}"))?;
    if !curl.status.success() {
        let err = String::from_utf8_lossy(&curl.stderr);
        return Err(format!("could not download {name}: {}", err.trim()));
    }
    let sum_file = dir.join("SHA256SUMS");
    fs::write(&sum_file, format!("{sum}  {}\n", file.display()))
        .map_err(|e| format!("cannot write {name}'s sum: {e}"))?;
    let check = Command::new("sha256sum")
        .env_clear()
        .env("PATH", path)
        .arg("-c")
        .arg(&sum_file)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::piped())
        .output()
        .map_err(|e| format!("cannot check {name}: {e}"))?;
    if !check.status.success() {
        return Err(format!("{name} did not match its sum ({sum}): refusing to install it"));
    }
    let dpkg = Command::new("dpkg")
        .env_clear()
        .env("PATH", path)
        .args(["-i", "--force-confnew"])
        .arg(&file)
        .output()
        .map_err(|e| format!("cannot run dpkg: {e}"))?;
    if !dpkg.status.success() {
        let err = String::from_utf8_lossy(&dpkg.stderr);
        return Err(format!("could not install {name}: {}", err.trim()));
    }
    let _ = fs::remove_dir_all(&dir);
    Ok(())
}

fn tempfile_dir() -> std::io::Result<PathBuf> {
    let mut dir = std::env::temp_dir();
    dir.push(format!("weft-pasta-keepalive-{}", std::process::id()));
    fs::create_dir_all(&dir)?;
    Ok(dir)
}

/// Ends pasta processes still running (the old binary stays mapped until they exit).
fn end_running_pastas(path: &str) {
    for name in PASTAS {
        let _ = Command::new("pkill").env_clear().env("PATH", path).args(["-x", name]).status();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    fn stand_in(version: &str, system: &str, arch: &str, deb: Option<(&str, &str)>) -> (Host, PathBuf) {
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
        fs::write(root.join("bin/pkill"), "#!/bin/sh\nexit 0\n").unwrap();
        fs::set_permissions(root.join("bin/pkill"), fs::Permissions::from_mode(0o755)).unwrap();
        let host = Host {
            path: format!("{}:/usr/bin:/bin", root.join("bin").display()),
            os_release: os,
            arch: arch.to_owned(),
            root: true,
        };
        (host, noted)
    }

    #[test]
    fn leaves_a_new_enough_pasta_alone() {
        let (host, noted) = stand_in("0.0~git20260120.386b5f5-1", "ubuntu:noble", "x86_64", None);
        assert!(ensure(&host).is_ok());
        assert!(!noted.exists());
    }

    #[test]
    fn upgrades_ubuntu_24_04_when_root() {
        let (host, noted) = stand_in(
            "0.0~git20240220.1e6f92b-1",
            "ubuntu:noble",
            "x86_64",
            Some(("passt_0.0~git20260120.386b5f5-1_amd64.deb", SUM_AMD64)),
        );
        assert!(ensure(&host).is_ok(), "upgrade must succeed");
        let installed = fs::read_to_string(&noted).unwrap();
        assert!(installed.contains("passt_0.0~git20260120.386b5f5-1_amd64.deb"), "{installed}");
    }

    #[test]
    fn refuses_when_not_root() {
        let (mut host, noted) = stand_in("0.0~git20240220.1e6f92b-1", "ubuntu:noble", "x86_64", None);
        host.root = false;
        let err = ensure(&host).unwrap_err();
        assert!(err.contains("not root"), "{err}");
        assert!(!noted.exists());
    }

    #[test]
    fn refuses_a_bad_sum() {
        let (host, noted) = stand_in(
            "0.0~git20240220.1e6f92b-1",
            "ubuntu:noble",
            "x86_64",
            Some(("passt_0.0~git20260120.386b5f5-1_amd64.deb", &"0".repeat(64))),
        );
        let err = ensure(&host).unwrap_err();
        assert!(err.contains("did not match its sum"), "{err}");
        assert!(!noted.exists());
    }
}
