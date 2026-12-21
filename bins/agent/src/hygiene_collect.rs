//! Read-only host probes for Server Hygiene & Patch Status (decision 0208). Safe when commands or files are missing.

use std::path::Path;
use std::process::Command;
use std::time::Duration;

use weft_contracts::{CveSummaryView, HygienePayload, VERSION};
use weft_domain::{
    LOCKDOWN_TABLE, Timestamp, apt_check, cert_days_left, nft_has_table, reboot_required, sshd_password_auth,
    ufw_active, unattended_standing, updates_available,
};

/// How long a probe may run before it is abandoned.
const PROBE_TIMEOUT: Duration = Duration::from_secs(5);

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
    if let Some(text) = run_capture(&["/usr/lib/update-notifier/apt-check"])
        && let Some((updates, security)) = apt_check(&text)
    {
        return (Some(updates), Some(security));
    }
    // apt-check writes to stderr; also try combining.
    if let Some(text) = read_file(Path::new("/var/lib/update-notifier/updates-available"))
        && let Some((updates, security)) = updates_available(&text)
    {
        return (Some(updates), Some(security));
    }
    // Dry-run simulation is heavier; only used when the notifier files are absent.
    if let Some(text) = run_capture(&["apt-get", "-s", "upgrade"]) {
        let security = text
            .lines()
            .filter(|l| l.contains("Inst ") && l.to_ascii_lowercase().contains("security"))
            .count() as u32;
        let updates = text.lines().filter(|l| l.starts_with("Inst ")).count() as u32;
        if updates > 0 || security > 0 || text.contains("0 upgraded") {
            return (Some(updates), Some(security));
        }
    }
    (None, None)
}

fn unattended_upgrades() -> weft_domain::UnattendedStanding {
    if let Some(text) = run_capture(&["systemctl", "is-active", "unattended-upgrades"]) {
        let standing = unattended_standing(&text);
        if standing != weft_domain::UnattendedStanding::Unknown {
            return standing;
        }
    }
    if let Some(text) = run_capture(&["systemctl", "is-enabled", "unattended-upgrades"]) {
        return unattended_standing(&text);
    }
    // Config present without systemd is still a positive signal on Ubuntu installs Weft locked down.
    if Path::new("/etc/apt/apt.conf.d/50unattended-upgrades").exists() {
        return weft_domain::UnattendedStanding::Active;
    }
    weft_domain::UnattendedStanding::Unknown
}

fn ssh_passwords() -> Option<bool> {
    if let Some(text) = run_capture(&["sshd", "-T"])
        && let Some(v) = sshd_password_auth(&text)
    {
        return Some(v);
    }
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
    if let Some(text) = run_capture(&["ufw", "status"])
        && let Some(v) = ufw_active(&text)
    {
        return Some(v);
    }
    if let Some(text) = run_capture(&["nft", "list", "tables"]) {
        if nft_has_table(&text, LOCKDOWN_TABLE) || nft_has_table(&text, "filter") {
            return Some(true);
        }
        // nft answered but no filter-like table: treat as inactive only when clearly empty of inet/ip tables.
        if text.trim().is_empty() {
            return Some(false);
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
    // Same release tree the agent / weft-runtime share when installed from Weft.
    let current = data_dir.join("releases").join("current");
    if let Ok(target) = std::fs::read_link(&current)
        && let Some(name) = target.file_name().and_then(|n| n.to_str())
        && !name.is_empty()
    {
        return Some(name.to_owned());
    }
    if let Some(text) = run_capture(&["weft-runtime", "--version"]) {
        let word = text.split_whitespace().last()?.trim();
        if !word.is_empty() {
            return Some(word.trim_start_matches('v').to_owned());
        }
    }
    None
}

fn read_file(path: &Path) -> Option<String> {
    std::fs::read_to_string(path).ok()
}

fn run_capture(argv: &[&str]) -> Option<String> {
    let (program, args) = argv.split_first()?;
    let mut child = Command::new(program);
    child.args(args);
    // Merge stderr: apt-check prints there.
    child.stdout(std::process::Stdio::piped());
    child.stderr(std::process::Stdio::piped());
    let mut child = child.spawn().ok()?;
    let started = std::time::Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if started.elapsed() > PROBE_TIMEOUT => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(50)),
            Err(_) => return None,
        }
    }
    let output = child.wait_with_output().ok()?;
    let mut text = String::from_utf8_lossy(&output.stdout).into_owned();
    if !output.stderr.is_empty() {
        if !text.is_empty() {
            text.push('\n');
        }
        text.push_str(&String::from_utf8_lossy(&output.stderr));
    }
    Some(text)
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
}
