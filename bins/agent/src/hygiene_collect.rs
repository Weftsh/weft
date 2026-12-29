//! Read-only host probes for Server Hygiene & Patch Status (decision 0212). Safe when files are missing.
//!
//! Probes are **file reads only** — never subprocesses. Paths are rooted at `/` in production, or a fixture
//! root in tests (`collect_from`). Every read goes through `host_files`, which tells a file that is not there from one
//! this agent may not open: a check that rests on the second is not known, never passed.

use std::path::Path;

use weft_contracts::{CveSummaryView, HygienePayload, VERSION};
use weft_domain::ssh::guard::{GuardReport, REPORT_FILE};
use weft_domain::{
    DiskUse, HostFile, LOCKDOWN_TABLE, SaidVersion, SshGuard, TLS_ATTENTION_DAYS, Timestamp,
    UnattendedStanding, apt_reads, apt_upgrades_itself, cert_days_left, nft_has_table, reboot_required,
    sshd_takes_passwords, ufw_active, updates_available,
};

use crate::host_files;

/// How old the package lists may be for the updates counted from them to count. apt's timer reads them twice a day, so
/// three days of none is a server whose lists no longer say what waits.
const LISTS_LAST_MS: u64 = 3 * 24 * 60 * 60_000;

/// apt's timer that installs what `unattended-upgrades` picks.
const UPGRADE_TIMER: &str = "apt-daily-upgrade.timer";

/// Gathers posture checks from the live host (`/`), whose router answers for the names in `served` and whose disk is as
/// full as `disk` says.
pub(crate) fn collect(
    data_dir: &Path,
    served: &[String],
    disk: Option<DiskUse>,
    now: Timestamp,
) -> HygienePayload {
    collect_from(Path::new("/"), data_dir, served, disk, now)
}

/// Gathers posture checks under `root` (production: `/`; tests: a temp tree of Weft lockdown files).
pub(crate) fn collect_from(
    root: &Path,
    data_dir: &Path,
    served: &[String],
    disk: Option<DiskUse>,
    now: Timestamp,
) -> HygienePayload {
    let (updates_pending, security_updates_pending) = pending_updates(root, now).unzip();
    let reboot = reboot_required(host_files::is_there(&root.join("var/run/reboot-required")) == Some(true));
    let unattended = unattended_upgrades(root);
    let ssh_password_auth = ssh_passwords(root);
    let ssh_guard = ssh_guard(root, now).map(Into::into);
    let firewall_active = firewall(root);
    let tls_cert_expires_in_days = tls_days(data_dir, served, now);
    let runtime_version = runtime_version(data_dir);
    HygienePayload {
        security_updates_pending,
        updates_pending,
        reboot_required: reboot,
        unattended_upgrades: unattended.as_str().to_owned(),
        ssh_password_auth,
        ssh_guard,
        firewall_active,
        tls_cert_expires_in_days,
        disk: disk.map(Into::into),
        agent_version: Some(VERSION.into()),
        runtime_version,
        cve_summary: Some(CveSummaryView {
            source: "none".into(),
            findings: 0,
            note: Some("optional OSV/Trivy summary not configured".into()),
        }),
    }
}

/// The updates waiting, and those of them for security, as Ubuntu's update-notifier last counted them; nothing once
/// apt has stopped reading its lists. The counts' own file says nothing of that: it is written again after any change
/// of a package, from the same old lists. apt leaves its stamp only when it has read every list.
fn pending_updates(root: &Path, now: Timestamp) -> Option<(u32, u32)> {
    let read = host_files::written(&root.join("var/lib/apt/periodic/update-success-stamp"))?;
    if read.as_millis().abs_diff(now.as_millis()) > LISTS_LAST_MS {
        return None;
    }
    match host_files::file(&root.join("var/lib/update-notifier/updates-available")) {
        HostFile::Said(text) => updates_available(&text),
        HostFile::Absent | HostFile::Unreadable => None,
    }
}

/// Whether security updates are installed with nobody asking: apt's config asks for it, the program that does it is
/// installed, and the timer that runs it is on. Any one of them missing and nothing is.
fn unattended_upgrades(root: &Path) -> UnattendedStanding {
    let apt = root.join("etc/apt");
    let parts = apt.join("apt.conf.d");
    let (Some(true), Ok(names)) = (host_files::is_there(&parts), host_files::names(&parts)) else {
        return UnattendedStanding::Unknown;
    };
    let mut files: Vec<HostFile> =
        names.iter().filter(|name| apt_reads(name)).map(|name| host_files::file(&parts.join(name))).collect();
    // apt reads its main file after the parts.
    files.push(host_files::file(&apt.join("apt.conf")));
    let units = root.join("etc/systemd/system");
    let masked = host_files::link(&units.join(UPGRADE_TIMER)).is_some_and(|to| to == Path::new("/dev/null"));
    let timer = if masked {
        Some(false)
    } else {
        host_files::is_there(&units.join("timers.target.wants").join(UPGRADE_TIMER))
    };
    let there = |is: Option<bool>| match is {
        Some(true) => UnattendedStanding::Active,
        Some(false) => UnattendedStanding::Inactive,
        None => UnattendedStanding::Unknown,
    };
    let needs = [
        apt_upgrades_itself(&files),
        there(host_files::is_there(&root.join("usr/bin/unattended-upgrade"))),
        there(timer),
    ];
    let missing = needs.contains(&UnattendedStanding::Inactive);
    let unknown = needs.contains(&UnattendedStanding::Unknown);
    match (missing, unknown) {
        (true, _) => UnattendedStanding::Inactive,
        (false, true) => UnattendedStanding::Unknown,
        (false, false) => UnattendedStanding::Active,
    }
}

fn ssh_passwords(root: &Path) -> Option<bool> {
    let main = host_files::file(&root.join("etc/ssh/sshd_config"));
    sshd_takes_passwords(&main, &|pattern| {
        // sshd looks for a name with no `/` before it beside its own config; every one is found under `root`.
        let pattern =
            if pattern.starts_with('/') { pattern.to_owned() } else { format!("etc/ssh/{pattern}") };
        host_files::matching(root, &pattern)
    })
}

/// Whether SSH guessing is blocked, as the runtime service last wrote; nothing where it wrote nothing that still holds.
fn ssh_guard(root: &Path, now: Timestamp) -> Option<SshGuard> {
    let HostFile::Said(text) = host_files::file(&root.join(REPORT_FILE.trim_start_matches('/'))) else {
        return None;
    };
    let GuardReport { on, blocked, .. } = GuardReport::known(serde_json::from_str(&text), now)?;
    Some(SshGuard { on, blocked })
}

fn firewall(root: &Path) -> Option<bool> {
    let own = match host_files::file(&root.join("etc/weft/firewall.nft")) {
        HostFile::Said(text) => Some(nft_has_table(&text, LOCKDOWN_TABLE)),
        HostFile::Absent => Some(false),
        HostFile::Unreadable => None,
    };
    match (own, ufw(root)) {
        (Some(true), _) | (_, Some(true)) => Some(true),
        (Some(false), ufw) => ufw,
        (None, _) => None,
    }
}

fn ufw(root: &Path) -> Option<bool> {
    let HostFile::Said(text) = host_files::file(&root.join("etc/ufw/ufw.conf")) else { return None };
    let set = |to: [&str; 2]| {
        text.lines()
            .any(|l| to.iter().any(|value| l.trim().eq_ignore_ascii_case(&format!("ENABLED={value}"))))
    };
    if set(["yes", "true"]) {
        Some(true)
    } else if set(["no", "false"]) {
        Some(false)
    } else {
        ufw_active(&text)
    }
}

/// Fewest days left on the certificate of any name in `served`. The router keeps a certificate's file when its name is
/// gone, so what is in the folder alone says nothing of what visitors meet. One that is there and cannot be read may
/// be the next to end, so beside it only a certificate that is ending is worth saying.
fn tls_days(data_dir: &Path, served: &[String], now: Timestamp) -> Option<i64> {
    let dir = data_dir.join("certs");
    let mut all_read = true;
    let mut fewest: Option<i64> = None;
    for host in served {
        // As the router does, the later of its own and the wildcard over it.
        let wildcard = host.split_once('.').map(|(_, domain)| format!("_.{domain}"));
        let mut latest = None;
        for name in [Some(host.clone()), wildcard].into_iter().flatten() {
            match host_files::file(&dir.join(format!("{name}.json"))) {
                HostFile::Absent => {}
                HostFile::Unreadable => all_read = false,
                HostFile::Said(text) => match not_after(&text) {
                    Some(until) => latest = latest.max(Some(until)),
                    None => all_read = false,
                },
            }
        }
        if let Some(days) = latest.map(|until| cert_days_left(until, now)) {
            fewest = Some(fewest.map_or(days, |fewest| fewest.min(days)));
        }
    }
    fewest.filter(|days| all_read || *days < TLS_ATTENTION_DAYS)
}

fn not_after(certificate: &str) -> Option<u64> {
    serde_json::from_str::<serde_json::Value>(certificate).ok()?.get("not_after")?.as_u64()
}

fn runtime_version(data_dir: &Path) -> Option<SaidVersion> {
    let target = host_files::link(&data_dir.join("releases").join("current"))?;
    target.file_name().and_then(|name| name.to_str()).filter(|name| !name.is_empty()).map(SaidVersion::new)
}

#[cfg(test)]
#[path = "hygiene_collect_tests.rs"]
mod tests;
