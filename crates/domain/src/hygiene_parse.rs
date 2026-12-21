//! Pure parsers for Server Hygiene & Patch Status probes (decision 0208): apt / updates-available, sshd, ufw,
//! nftables, unattended-upgrades, and certificate `not_after` stamps. No I/O.

use crate::Timestamp;
use crate::hygiene::UnattendedStanding;

/// `/usr/lib/update-notifier/apt-check` prints `updates;security` on stderr (or stdout).
#[must_use]
pub fn apt_check(output: &str) -> Option<(u32, u32)> {
    let line = output.lines().find(|line| !line.trim().is_empty())?.trim();
    let (updates, security) = line.split_once(';')?;
    Some((updates.trim().parse().ok()?, security.trim().parse().ok()?))
}

/// `/var/lib/update-notifier/updates-available` human text, e.g. "5 updates can be applied immediately." and
/// "2 of these updates are security updates."
#[must_use]
pub fn updates_available(text: &str) -> Option<(u32, u32)> {
    let mut updates = None;
    let mut security = None;
    for line in text.lines() {
        let lower = line.to_ascii_lowercase();
        if lower.contains("security update")
            && let Some(n) = first_number(line)
        {
            security = Some(n);
        } else if lower.contains("update")
            && (lower.contains("can be applied") || lower.contains("available"))
            && let Some(n) = first_number(line)
        {
            updates = Some(n);
        }
    }
    match (updates, security) {
        (Some(u), Some(s)) => Some((u, s)),
        (Some(u), None) => Some((u, 0)),
        (None, Some(s)) => Some((s, s)),
        (None, None) => None,
    }
}

fn first_number(line: &str) -> Option<u32> {
    let digits: String =
        line.chars().skip_while(|c| !c.is_ascii_digit()).take_while(|c| c.is_ascii_digit()).collect();
    digits.parse().ok()
}

/// `sshd -T` (or a dumped sshd_config): `passwordauthentication yes|no`.
#[must_use]
pub fn sshd_password_auth(text: &str) -> Option<bool> {
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let lower = line.to_ascii_lowercase();
        let rest = lower
            .strip_prefix("passwordauthentication")
            .or_else(|| lower.strip_prefix("passwordauthentication "));
        let Some(rest) = rest else { continue };
        let value = rest.split_whitespace().next()?.trim_matches('"');
        return match value {
            "yes" | "true" | "1" => Some(true),
            "no" | "false" | "0" => Some(false),
            _ => None,
        };
    }
    None
}

/// `ufw status` summary: active when the first Status line says active.
#[must_use]
pub fn ufw_active(text: &str) -> Option<bool> {
    for line in text.lines() {
        let lower = line.trim().to_ascii_lowercase();
        if let Some(rest) = lower.strip_prefix("status:") {
            let value = rest.trim();
            return Some(value.starts_with("active"));
        }
    }
    None
}

/// `nft list tables` / `nft list table …` output: true when `table` appears (e.g. `weft_lockdown` or `filter`).
#[must_use]
pub fn nft_has_table(text: &str, table: &str) -> bool {
    let needle = table.to_ascii_lowercase();
    text.lines().any(|line| {
        let lower = line.to_ascii_lowercase();
        lower.contains("table") && lower.split_whitespace().any(|word| word == needle)
    })
}

/// `systemctl is-active unattended-upgrades` (or is-enabled): active / inactive / unknown.
#[must_use]
pub fn unattended_standing(text: &str) -> UnattendedStanding {
    match text.trim().to_ascii_lowercase().as_str() {
        "active" | "enabled" => UnattendedStanding::Active,
        "inactive" | "failed" | "disabled" | "dead" => UnattendedStanding::Inactive,
        _ => UnattendedStanding::Unknown,
    }
}

/// Whether `/var/run/reboot-required` (or a stand-in path) exists: the agent passes the boolean from `Path::exists`.
#[must_use]
pub fn reboot_required(exists: bool) -> bool {
    exists
}

/// Days left until `not_after` (milliseconds since the epoch), from `now`. Negative when already expired.
#[must_use]
pub fn cert_days_left(not_after: u64, now: Timestamp) -> i64 {
    let left_ms = not_after as i64 - now.as_millis() as i64;
    left_ms.div_euclid(86_400_000)
}

#[cfg(test)]
#[path = "hygiene_parse_tests.rs"]
mod tests;
