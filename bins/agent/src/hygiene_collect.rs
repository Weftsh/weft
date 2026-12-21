//! Read-only host probes for Server Hygiene & Patch Status (decision 0212). Safe when files are missing.
//!
//! Probes are **file reads only** — never subprocesses. Paths are rooted at `/` in production, or a fixture
//! root in tests (`collect_from`).

use std::path::{Path, PathBuf};

use weft_contracts::{CveSummaryView, HygienePayload, VERSION};
use weft_domain::{
    LOCKDOWN_TABLE, Timestamp, cert_days_left, nft_has_table, reboot_required, sshd_password_auth,
    ufw_active, unattended_periodic, updates_available,
};

/// Gathers posture checks from the live host (`/`).
pub(crate) fn collect(data_dir: &Path, now: Timestamp) -> HygienePayload {
    collect_from(Path::new("/"), data_dir, now)
}

/// Gathers posture checks under `root` (production: `/`; tests: a temp tree of Weft lockdown files).
pub(crate) fn collect_from(root: &Path, data_dir: &Path, now: Timestamp) -> HygienePayload {
    let (updates_pending, security_updates_pending) = pending_updates(root);
    let reboot = reboot_required(root.join("var/run/reboot-required").exists());
    let unattended = unattended_upgrades(root);
    let ssh_password_auth = ssh_passwords(root);
    let firewall_active = firewall(root);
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
        cve_summary: Some(CveSummaryView {
            source: "none".to_owned(),
            findings: 0,
            note: Some("optional OSV/Trivy summary not configured".to_owned()),
        }),
    }
}

fn pending_updates(root: &Path) -> (Option<u32>, Option<u32>) {
    if let Some(text) = read_file(&root.join("var/lib/update-notifier/updates-available"))
        && let Some((updates, security)) = updates_available(&text)
    {
        return (Some(updates), Some(security));
    }
    (None, None)
}

fn unattended_upgrades(root: &Path) -> weft_domain::UnattendedStanding {
    let dir = root.join("etc/apt/apt.conf.d");
    let Ok(entries) = std::fs::read_dir(&dir) else {
        return weft_domain::UnattendedStanding::Unknown;
    };
    let mut names: Vec<PathBuf> = entries.flatten().map(|e| e.path()).filter(|p| p.is_file()).collect();
    names.sort();
    let mut joined = String::new();
    for path in names {
        if let Some(text) = read_file(&path) {
            joined.push_str(&text);
            joined.push('\n');
        }
    }
    unattended_periodic(&joined)
}

fn ssh_passwords(root: &Path) -> Option<bool> {
    // OpenSSH Include of sshd_config.d/*.conf is first-match-wins in lexical order (00-weft.conf before
    // provider drop-ins). Read those before the main file.
    let drop_ins = root.join("etc/ssh/sshd_config.d");
    if drop_ins.is_dir()
        && let Ok(entries) = std::fs::read_dir(&drop_ins)
    {
        let mut confs: Vec<PathBuf> = entries
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().and_then(|e| e.to_str()) == Some("conf") && p.is_file())
            .collect();
        confs.sort();
        for path in confs {
            if let Some(text) = read_file(&path)
                && let Some(v) = sshd_password_auth(&text)
            {
                return Some(v);
            }
        }
    }
    if let Some(text) = read_file(&root.join("etc/ssh/sshd_config")) {
        return sshd_password_auth(&text);
    }
    None
}

fn firewall(root: &Path) -> Option<bool> {
    if let Some(text) = read_file(&root.join("etc/weft/firewall.nft"))
        && nft_has_table(&text, LOCKDOWN_TABLE)
    {
        return Some(true);
    }
    if let Some(text) = read_file(&root.join("etc/ufw/ufw.conf")) {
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
#[path = "hygiene_collect_tests.rs"]
mod tests;
