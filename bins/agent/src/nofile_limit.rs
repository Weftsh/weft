//! Open-file ceiling on upgrade (decision 0204): raise this process's soft `RLIMIT_NOFILE` immediately, and
//! as root write a systemd drop-in so servers provisioned before `LimitNOFILE` was in the unit file still get
//! the hard limit on the next start — without a full reinstall.

use std::path::Path;
use std::process::Command;
use std::time::Duration;

use weft_adapter_buildah::OPEN_FILES;

/// Drop-in name under each unit's `.d` folder: after any older Weft drop-ins, before admin overrides.
const DROPIN: &str = "99-weft-nofile.conf";

const UNITS: [&str; 3] = ["weft-agent.service", "weft-runtime.service", "weft-router.service"];

/// Raises this process's soft open-file limit toward 65,536 (never above its hard limit unless root). Called at
/// agent and runtime startup so a normal release upgrade fixes `EMFILE` without rewriting the main unit file.
pub(crate) fn raise_for_this_process() {
    match weft_adapter_buildah::raise_open_files() {
        Ok(n) => eprintln!("{}", said(n)),
        Err(why) => eprintln!("could not raise open-file limit: {why}"),
    }
}

/// What the log says of a soft limit that ended at `n`.
fn said(n: u64) -> String {
    if n >= OPEN_FILES {
        return format!("open-file limit is {n} (decision 0204)");
    }
    format!(
        "open-file limit is {n}: the hard limit caps it (install Weft again, or wait for the runtime service to \
         write LimitNOFILE)"
    )
}

/// As root, writes `LimitNOFILE=65536` drop-ins for the units when missing or stale, then reloads systemd. No-op when
/// not root or when the units are already covered. Restarts none of them: each process raises its soft limit as it
/// starts; the drop-in covers hard limits on the next start.
pub(crate) fn reconcile_systemd_units() {
    reconcile_at(Path::new("/etc/systemd/system"), is_root());
}

/// As [`reconcile_systemd_units`], with the units directory and whether this process is root injectable for
/// tests. Production always passes `/etc/systemd/system` and the real uid.
pub(crate) fn reconcile_at(units: &Path, root: bool) {
    if !root {
        return;
    }
    let mut wrote = false;
    for unit in UNITS {
        match ensure_dropin(units, unit) {
            Ok(true) => {
                eprintln!("wrote LimitNOFILE={OPEN_FILES} drop-in for {unit} (decision 0204)");
                wrote = true;
            }
            Ok(false) => {}
            Err(why) => eprintln!("could not write LimitNOFILE drop-in for {unit}: {why}"),
        }
    }
    if wrote {
        // systemd answers at once, or something is wrong with it: apps are not kept waiting for that.
        let reloaded =
            weft_os::status_within(Command::new("systemctl").arg("daemon-reload"), Duration::from_secs(60));
        match reloaded {
            Ok(status) if status.success() => {}
            Ok(status) => eprintln!("systemctl daemon-reload left with {status}"),
            Err(e) => eprintln!("systemctl daemon-reload: {e}"),
        }
    }
}

fn is_root() -> bool {
    rustix::process::getuid().as_raw() == 0
}

/// Ensures `<units>/{unit}.d/99-weft-nofile.conf` holds `LimitNOFILE=65536`. True when it wrote or rewrote the file.
pub(crate) fn ensure_dropin(units: &Path, unit: &str) -> Result<bool, String> {
    let dir = units.join(format!("{unit}.d"));
    let path = dir.join(DROPIN);
    let body = format!(
        "# Weft: open-file ceiling for Dockerfile builds and apps (decision 0204).\n\
         # Written by the runtime service so upgrades before LimitNOFILE was in the unit still get it.\n\
         [Service]\n\
         LimitNOFILE={OPEN_FILES}\n"
    );
    if path.is_file() && std::fs::read_to_string(&path).is_ok_and(|have| have == body) {
        return Ok(false);
    }
    std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let tmp = dir.join(format!(".{DROPIN}.new"));
    std::fs::write(&tmp, &body).map_err(|e| format!("{}: {e}", tmp.display()))?;
    std::fs::rename(&tmp, &path).map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use weft_testkit::TempDir;

    #[test]
    fn writes_a_limitnofile_dropin_once_and_leaves_a_matching_one_alone() {
        let dir = TempDir::new("nofile-unit");
        let units = dir.path();
        assert!(ensure_dropin(units, "weft-agent.service").unwrap());
        let path = units.join("weft-agent.service.d").join(DROPIN);
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains(&format!("LimitNOFILE={OPEN_FILES}\n")), "{text}");
        assert!(!ensure_dropin(units, "weft-agent.service").unwrap(), "idempotent");
        std::fs::write(&path, "# stale\n[Service]\nLimitNOFILE=1024\n").unwrap();
        assert!(ensure_dropin(units, "weft-agent.service").unwrap(), "rewrites a stale drop-in");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), text);
    }

    #[test]
    fn reconcile_at_writes_each_units_dropin_only_when_root() {
        let dir = TempDir::new("nofile-reconcile");
        let units = dir.path();
        reconcile_at(units, false);
        assert_eq!(
            std::fs::read_dir(units).unwrap().count(),
            0,
            "non-root must leave the units directory alone"
        );
        reconcile_at(units, true);
        for unit in UNITS {
            let path = units.join(format!("{unit}.d")).join(DROPIN);
            let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path:?}: {e}"));
            assert!(text.contains(&format!("LimitNOFILE={OPEN_FILES}\n")), "{unit}: {text}");
        }
        // Idempotent: matching drop-ins are left alone (reconcile_at then has nothing to daemon-reload).
        reconcile_at(units, true);
        for unit in UNITS {
            assert!(!ensure_dropin(units, unit).unwrap(), "{unit} drop-in already matched");
        }
    }

    /// The router's was missing here and in its unit: it served with systemd's 1,024 (decision 0204).
    #[test]
    fn every_service_that_lasts_may_have_as_many_files_open_newly_installed_or_not() {
        let server = weft_domain::ServerId::parse("srv_1").unwrap();
        let settings = weft_application::InstallSettings {
            server: &server,
            control_plane: "https://cp.example.com",
            agent_token: "a-token-of-at-least-thirty-two-chars",
            releases: "https://github.com/weftsh/weft/releases/download",
            version: "0.1.0",
            release_key: None,
            locked_down: false,
        };
        let script = weft_application::install_script(&settings).unwrap();
        let units = script.split("cat > /etc/systemd/system/").skip(1);
        let mut lasting: Vec<&str> = units
            .filter_map(|unit| unit.split_once(" <<'WEFT_UNIT'\n"))
            .map(|(name, rest)| (name, rest.split("\nWEFT_UNIT\n").next().unwrap_or_default()))
            .filter(|(_, unit)| unit.contains("\nRestart=always\n"))
            .inspect(|(name, unit)| {
                assert!(unit.contains(&format!("\nLimitNOFILE={OPEN_FILES}\n")), "{name}: {unit}");
            })
            .map(|(name, _)| name)
            .collect();
        lasting.sort_unstable();
        let mut covered = UNITS;
        covered.sort_unstable();
        assert_eq!(lasting, covered, "the servers installed before get the same");
    }

    #[test]
    fn a_limit_below_the_ceiling_is_said_to_be_capped_and_not_to_have_failed() {
        let capped = said(20_000);
        assert!(capped.starts_with("open-file limit is 20000: the hard limit caps it"), "{capped}");
        assert!(!capped.contains("could not"), "{capped}");
        assert_eq!(said(OPEN_FILES), "open-file limit is 65536 (decision 0204)");
    }

    #[test]
    fn raise_is_safe_to_call_on_every_agent_start() {
        let first = weft_adapter_buildah::raise_open_files().expect("raise");
        let again = weft_adapter_buildah::raise_open_files().expect("idempotent");
        assert_eq!(first, again);
        assert!(again >= 1_024, "never below the old systemd soft default: {again}");
    }
}
