//! Read-only host probes for Server Hygiene & Patch Status (decision 0208). Safe when files are missing.
//!
//! Probes are **file reads only** — never subprocesses. Spawning apt-check / systemctl / sshd / ufw on the
//! agent's house-keeping thread contended with the shared features runtime on CI and blew the 3 s
//! "waiting agent starts a deploy" window. Unknown is correct when a file is absent.

use std::path::Path;

use weft_contracts::{CveSummaryView, HygienePayload, VERSION};
use weft_domain::{
    Timestamp, cert_days_left, reboot_required, sshd_password_auth, ufw_active, updates_available,
};

/// Gathers posture checks from the host. Never blocks deploys; every probe degrades to unknown / absent.
pub(crate) fn collect(data_dir: &Path, now: Timestamp) -> HygienePayload {
    let (updates_pending, security_updates_pending) = pending_updates();
    let reboot = reboot_required(Path::new("/var/run/reboot-required").exists());
    let unattended = unattended_upgrades();
    let ssh_password_auth = ssh_passwords();
    let firewall_active = firewall();
    let tls_cert_expires_in_days = tls_days(data_dir, now);
    let runtime_version = runtime_version(data_dir);
    HygienePayload {
        security_updates_pending,
        updates_pending,
        reboot_required: reboot,
        unattended_upgrades: unattended.as_str().to_owned(),
        ssh_password_auth,
        firewall_active,
        tls_cert_expires_in_days,
        agent_version: Some(VERSION.to_owned()),
        runtime_version,
        // Informational extension point: no scanner is required.
        cve_summary: Some(CveSummaryView {
            source: "none".to_owned(),
            findings: 0,
            note: Some("optional OSV/Trivy summary not configured".to_owned()),
        }),
    }
}

fn pending_updates() -> (Option<u32>, Option<u32>) {
    // Ubuntu's update-notifier file only — never apt-check or apt-get (decision 0208).
    if let Some(text) = read_file(Path::new("/var/lib/update-notifier/updates-available"))
        && let Some((updates, security)) = updates_available(&text)
    {
        return (Some(updates), Some(security));
    }
    (None, None)
}

fn unattended_upgrades() -> weft_domain::UnattendedStanding {
    // Config present is the signal Weft's lockdown leaves; no systemctl (avoids dbus stalls in containers).
    if Path::new("/etc/apt/apt.conf.d/50unattended-upgrades").exists() {
        return weft_domain::UnattendedStanding::Active;
    }
    if Path::new("/etc/apt/apt.conf.d/20auto-upgrades").exists() {
        return weft_domain::UnattendedStanding::Active;
    }
    weft_domain::UnattendedStanding::Unknown
}

fn ssh_passwords() -> Option<bool> {
    for path in ["/etc/ssh/sshd_config", "/etc/ssh/sshd_config.d"] {
        let path = Path::new(path);
        if path.is_file() {
            if let Some(text) = read_file(path)
                && let Some(v) = sshd_password_auth(&text)
            {
                return Some(v);
            }
        } else if path.is_dir()
            && let Ok(entries) = std::fs::read_dir(path)
        {
            for entry in entries.flatten() {
                if let Some(text) = read_file(&entry.path())
                    && let Some(v) = sshd_password_auth(&text)
                {
                    return Some(v);
                }
            }
        }
    }
    None
}

fn firewall() -> Option<bool> {
    // ufw.conf is enough without invoking `ufw` (which can wait on locks).
    if let Some(text) = read_file(Path::new("/etc/ufw/ufw.conf")) {
        let enabled = text.lines().any(|l| {
            let t = l.trim();
            t.eq_ignore_ascii_case("ENABLED=yes") || t.eq_ignore_ascii_case("ENABLED=true")
        });
        let disabled = text.lines().any(|l| {
            let t = l.trim();
            t.eq_ignore_ascii_case("ENABLED=no") || t.eq_ignore_ascii_case("ENABLED=false")
        });
        if enabled {
            return Some(true);
        }
        if disabled {
            return Some(false);
        }
        // Fall through to status-shaped text if present.
        if let Some(v) = ufw_active(&text) {
            return Some(v);
        }
    }
    None
}

fn tls_days(data_dir: &Path, now: Timestamp) -> Option<i64> {
    let dir = data_dir.join("certs");
    let entries = std::fs::read_dir(&dir).ok()?;
    let mut min: Option<i64> = None;
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some("json") {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(&path) else { continue };
        let Ok(value) = serde_json::from_str::<serde_json::Value>(&text) else { continue };
        let Some(not_after) = value.get("not_after").and_then(|v| v.as_u64()) else { continue };
        let days = cert_days_left(not_after, now);
        min = Some(min.map_or(days, |m| m.min(days)));
    }
    min
}

fn runtime_version(data_dir: &Path) -> Option<String> {
    let current = data_dir.join("releases").join("current");
    if let Ok(target) = std::fs::read_link(&current)
        && let Some(name) = target.file_name().and_then(|n| n.to_str())
        && !name.is_empty()
    {
        return Some(name.to_owned());
    }
    None
}

fn read_file(path: &Path) -> Option<String> {
    std::fs::read_to_string(path).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use weft_testkit::TempDir;

    #[test]
    fn tls_days_reads_router_cert_files() {
        let dir = TempDir::new("hygiene-certs");
        let certs = dir.path().join("certs");
        std::fs::create_dir_all(&certs).unwrap();
        let now = Timestamp::from_millis(1_000_000_000_000);
        let soon = now.as_millis() + 3 * 86_400_000;
        let later = now.as_millis() + 30 * 86_400_000;
        std::fs::write(
            certs.join("a.json"),
            serde_json::json!({ "chain_pem": "", "key_pem": "", "not_after": soon }).to_string(),
        )
        .unwrap();
        std::fs::write(
            certs.join("b.json"),
            serde_json::json!({ "chain_pem": "", "key_pem": "", "not_after": later }).to_string(),
        )
        .unwrap();
        assert_eq!(tls_days(dir.path(), now), Some(3));
    }

    #[test]
    fn collect_never_panics_without_host_tools() {
        let dir = TempDir::new("hygiene-collect");
        let payload = collect(dir.path(), Timestamp::from_millis(1));
        assert_eq!(payload.agent_version.as_deref(), Some(VERSION));
        assert!(payload.cve_summary.is_some());
    }

    #[test]
    fn collect_is_file_only_and_finishes_immediately() {
        let dir = TempDir::new("hygiene-fast");
        let started = std::time::Instant::now();
        let _ = collect(dir.path(), Timestamp::from_millis(1));
        assert!(
            started.elapsed() < std::time::Duration::from_millis(200),
            "file-only collect must not stall house-keeping"
        );
    }
}
