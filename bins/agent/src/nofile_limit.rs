//! Open-file ceiling on upgrade (decision 0204): raise this process's soft `RLIMIT_NOFILE` immediately, and
//! as root write a systemd drop-in so servers provisioned before `LimitNOFILE` was in the unit file still get
//! the hard limit on the next start — without a full reinstall.

use std::path::Path;
use std::process::Command;
use std::time::Duration;

use weft_adapter_buildah::OPEN_FILES;

/// Drop-in name under each unit's `.d` folder: after any older Weft drop-ins, before admin overrides.
const DROPIN: &str = "99-weft-nofile.conf";

const UNITS: [&str; 2] = ["weft-agent.service", "weft-runtime.service"];

/// Raises this process's soft open-file limit toward 65,536 (never above its hard limit unless root). Called at
/// agent and runtime startup so a normal release upgrade fixes `EMFILE` without rewriting the main unit file.
pub(crate) fn raise_for_this_process() {
    match weft_adapter_buildah::raise_open_files() {
        Ok(n) => {
            if n >= OPEN_FILES {
                eprintln!("open-file limit is {n} (decision 0204)");
            } else {
                eprintln!(
                    "open-file limit raised only to {n}: the hard limit caps it (install Weft again, or wait for \
                     the runtime service to write LimitNOFILE)"
                );
            }
        }
        Err(why) => eprintln!("could not raise open-file limit: {why}"),
    }
}

/// As root, writes `LimitNOFILE=65536` drop-ins for the agent and runtime units when missing or stale, then
/// reloads systemd. No-op when not root or when the units are already covered. Does not restart the agent: the
/// process raise above covers soft limits now; the drop-in covers hard limits on the next start.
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
    fn reconcile_at_writes_both_unit_dropins_only_when_root() {
        let dir = TempDir::new("nofile-reconcile");
        let units = dir.path();
        reconcile_at(units, false);
        assert!(
            !units.join("weft-agent.service.d").exists() && !units.join("weft-runtime.service.d").exists(),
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

    #[test]
    fn raise_is_safe_to_call_on_every_agent_start() {
        let first = weft_adapter_buildah::raise_open_files().expect("raise");
        let again = weft_adapter_buildah::raise_open_files().expect("idempotent");
        assert_eq!(first, again);
        assert!(again >= 1_024, "never below the old systemd soft default: {again}");
    }
}
