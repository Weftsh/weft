//! Whether the pasta on this server acknowledges TCP keep-alive probes (decision 0202): upgrade Ubuntu 24.04's
//! archive package when this process is root (weft-runtime / a root agent), then refuse anything still too old.
//! A failed check is never cached: a non-root agent may race `weft-runtime`'s upgrade and must retry (decision 0207).

use std::process::Command;
use std::sync::OnceLock;

use super::upgrade;

/// The first pasta release that acknowledges keep-alive segments instead of treating them as duplicate ACKs
/// (passt 2024_11_21.238c69f). Ubuntu 24.04's archive is older (`0.0~git20240220`).
pub(crate) const SINCE: u32 = 20241121;

/// The date in a pasta `--version` line (`pasta 0.0~git20260120.386b5f5-1`), when it has one.
pub(crate) fn date_in(version: &str) -> Option<u32> {
    let start = version.find("git")? + 3;
    let digits: String = version[start..].chars().take(8).collect();
    if digits.len() != 8 || !digits.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    digits.parse().ok()
}

/// What `pasta --version` prints on its first line, with `path` as its PATH. Debian 13's prints nothing through a pipe:
/// it writes to a buffer and leaves with `_exit` (passt 2025_05_03, `conf.c`), so its package is asked instead.
pub(crate) fn version_line(path: &str) -> Result<String, String> {
    let mut version = Command::new("pasta");
    version.env_clear().env("PATH", path).arg("--version");
    let out = weft_os::output_within(&mut version, crate::cli::QUICK)
        .map_err(|e| format!("cannot run pasta: {e}"))?;
    if !out.status.success() {
        return Err(format!("pasta --version failed ({})", out.status));
    }
    let line = String::from_utf8_lossy(&out.stdout).lines().next().unwrap_or("").to_owned();
    if line.is_empty() { package_line(path) } else { Ok(line) }
}

/// The line a pasta that printed nothing would have printed, from the version of the package it came in.
fn package_line(path: &str) -> Result<String, String> {
    let nothing = "pasta --version printed nothing";
    let mut query = Command::new("dpkg-query");
    query.env_clear().env("PATH", path).args(["-W", "-f", "${Version}", "passt"]);
    let out = weft_os::output_within(&mut query, crate::cli::QUICK)
        .map_err(|e| format!("{nothing}, and dpkg-query cannot run: {e}"))?;
    let version = String::from_utf8_lossy(&out.stdout).trim().to_owned();
    if !out.status.success() || version.is_empty() {
        return Err(format!(
            "{nothing}, and dpkg-query knows no version of its package, passt ({})",
            out.status
        ));
    }
    Ok(format!("pasta {version}"))
}

/// Whether the pasta found on `PATH` acknowledges TCP keep-alives. On Ubuntu 24.04 as root, upgrades the package
/// first (decision 0202) so an agent rollout that restarts weft-runtime fixes existing servers. Ok(true) when this
/// call installed a newer package. Success is remembered for the process; failure is not, so a non-root agent can
/// retry while weft-runtime finishes the upgrade (decision 0207).
pub(crate) fn keeps_tcp_alive() -> Result<bool, String> {
    static READY: OnceLock<()> = OnceLock::new();
    if READY.get().is_some() {
        return Ok(false);
    }
    match upgrade::ensure(&upgrade::Host::ambient()) {
        Ok(upgraded) => {
            let _ = READY.set(());
            Ok(upgraded)
        }
        Err(why) => Err(why),
    }
}

/// For tests: the version floor alone, without upgrading or running pasta.
#[cfg(test)]
pub(crate) fn keeps_tcp_alive_line(line: &str) -> Result<(), String> {
    match date_in(line) {
        Some(date) if date >= SINCE => Ok(()),
        _ => Err(format!(
            "pasta {line} drops idle TCP connections that use SO_KEEPALIVE (~10 s after the first probe): need \
             git{SINCE} or later (decision 0202). On Ubuntu 24.04 the weft-runtime service upgrades pasta when \
             the agent moves to a newer release, which is how a server Weft made in a cloud account gets it. On \
             one connected over SSH, once `weft servers rotate-key` has made an SSH key to add there if Weft holds \
             none, re-run `weft servers install`"
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_git_date_from_pastas_version() {
        assert_eq!(date_in("pasta 0.0~git20240220.1e6f92b-1"), Some(20240220));
        assert_eq!(date_in("pasta 0.0~git20260120.386b5f5-1"), Some(20260120));
        assert_eq!(date_in("passt 0.0~git20250503.587980c-2"), Some(20250503));
        assert_eq!(date_in("pasta without a date"), None);
    }

    /// Debian 13's pasta writes its version to a buffer and leaves with `_exit`, so through a pipe it says nothing
    /// (passt 2025_05_03, `conf.c`): its package says which one it is.
    #[test]
    fn asks_the_package_of_a_pasta_that_says_nothing_through_a_pipe() {
        let dir = weft_testkit::TempDir::new("pasta-says-nothing");
        let path = format!("{}:/usr/bin:/bin", dir.path().display());
        let stand_in = |name: &str, script: &str| weft_testkit::write_program(&dir.path().join(name), script);
        stand_in("pasta", "#!/bin/sh\nexit 0\n");
        stand_in(
            "dpkg-query",
            "#!/bin/sh\n[ \"$*\" = '-W -f ${Version} passt' ] || exit 2\nprintf '%s' 0.0~git20250503.587980c-2\n",
        );
        assert_eq!(version_line(&path), Ok("pasta 0.0~git20250503.587980c-2".to_owned()));

        stand_in("dpkg-query", "#!/bin/sh\nexit 1\n");
        let err = version_line(&path).unwrap_err();
        assert!(err.contains("printed nothing"), "{err}");
    }

    #[test]
    fn accepts_pasta_from_the_keepalive_fix_on() {
        assert!(keeps_tcp_alive_line("pasta 0.0~git20241121.238c69f-1").is_ok());
        assert!(keeps_tcp_alive_line("pasta 0.0~git20260120.386b5f5-1").is_ok());
        assert!(keeps_tcp_alive_line("pasta 0.0~git20250503.587980c-2").is_ok());
    }

    #[test]
    fn refuses_ubuntu_24_04s_pasta() {
        let err = keeps_tcp_alive_line("pasta 0.0~git20240220.1e6f92b-1").unwrap_err();
        assert!(err.contains("SO_KEEPALIVE"), "{err}");
        assert!(err.contains("decision 0202"), "{err}");
        assert!(err.contains("weft-runtime"), "{err}");
        let at = |words| err.find(words).unwrap_or_else(|| panic!("no {words:?} in: {err}"));
        assert!(at("a server Weft made") < at("one connected over SSH"), "{err}");
        assert!(at("one connected over SSH") < at("`weft servers rotate-key`"), "{err}");
        assert!(at("`weft servers rotate-key`") < at("`weft servers install`"), "{err}");
    }
}
