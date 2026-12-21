//! Pure parsers for Server Hygiene & Patch Status probes (decision 0212): apt / updates-available, sshd, ufw,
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
/// "2 of these updates are standard security updates.": the updates waiting, and those of them for security. Ubuntu
/// says the security ones a line for each place they come from, so those are added up. What it offers besides
/// ("1 additional security update can be applied with ESM Apps.") waits for a subscription this server has not got,
/// and is no update of its own.
#[must_use]
pub fn updates_available(text: &str) -> Option<(u32, u32)> {
    let mut updates = None;
    let mut security: Option<u32> = None;
    for line in text.lines() {
        let lower = line.to_ascii_lowercase();
        let Some(n) = first_number(line).filter(|_| !lower.contains("additional")) else { continue };
        if lower.contains("security update") {
            security = Some(security.unwrap_or(0).saturating_add(n));
        } else if lower.contains("update")
            && (lower.contains("can be applied") || lower.contains("available"))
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

/// `sshd -T` or an sshd_config fragment: `PasswordAuthentication yes|no` (also `=` form). Stops at a `Match`
/// block so host-wide settings above it win; requires whitespace or `=` right after the keyword.
#[must_use]
pub fn sshd_password_auth(text: &str) -> Option<bool> {
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let lower = line.to_ascii_lowercase();
        if lower.starts_with("match ") || lower == "match" {
            break;
        }
        let Some(after) = lower.strip_prefix("passwordauthentication") else { continue };
        let rest = match after.chars().next() {
            Some('=') => after.trim_start_matches(|c: char| c == '=' || c.is_whitespace()),
            Some(c) if c.is_whitespace() => after.trim_start_matches(|c: char| c == '=' || c.is_whitespace()),
            _ => continue,
        };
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

/// `nft list tables` / a Weft `firewall.nft` file: true when `table` appears (e.g. `weft_lockdown` or `filter`)
/// outside a comment.
#[must_use]
pub fn nft_has_table(text: &str, table: &str) -> bool {
    let needle = table.to_ascii_lowercase();
    text.lines().any(|line| {
        let lower = line.split('#').next().unwrap_or_default().to_ascii_lowercase();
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

/// Last `APT::Periodic::Unattended-Upgrade` assignment in apt.conf.d text (last assignment wins). `"0"` →
/// Inactive, a positive integer → Active, unset → Unknown.
#[must_use]
pub fn unattended_periodic(text: &str) -> UnattendedStanding {
    let mut last: Option<u32> = None;
    for line in text.lines() {
        let code = line.split("//").next().unwrap_or(line);
        let lower = code.trim().to_ascii_lowercase();
        let Some(after) = lower.strip_prefix("apt::periodic::unattended-upgrade") else { continue };
        let rest = after.trim_start_matches(|c: char| c == ':' || c.is_whitespace() || c == '"');
        let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
        if let Ok(n) = digits.parse::<u32>() {
            last = Some(n);
        }
    }
    match last {
        Some(0) => UnattendedStanding::Inactive,
        Some(_) => UnattendedStanding::Active,
        None => UnattendedStanding::Unknown,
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
