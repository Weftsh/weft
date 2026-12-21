//! Static syntax checks for the production deploy scripts under `.github/deploy/`, and that install /
//! deploy pack, validate, reload and roll back the weft-sh Caddyfile.

use std::path::Path;
use std::process::Command;

/// Where the deploy scripts live.
pub(crate) const DIR: &str = ".github/deploy";
const INSTALL: &str = ".github/deploy/install.sh";
const DEPLOY_YML: &str = ".github/workflows/deploy.yml";

/// What install.sh must do with an optional packed Caddyfile, and heal `/etc/weft` before restart (0205).
const INSTALL_NEEDLES: &[&str] = &[
    "WEFT_DEPLOY_CADDYFILE",
    "WEFT_DEPLOY_CADDY_BIN",
    "validate --config",
    "--adapter caddyfile",
    "reload caddy",
    "keep/Caddyfile",
    "keep/deployed",
    "heal_etc_weft",
    "chown root:weft",
    "chmod 0750",
    "WEFT_DEPLOY_ETC_WEFT",
];

/// What deploy.yml must do so production actually receives and can roll back the Caddyfile, and heal `/etc/weft`.
const DEPLOY_NEEDLES: &[&str] = &[
    "cp .github/deploy/Caddyfile dist/Caddyfile",
    "keep/Caddyfile",
    "keep/deployed",
    "reload caddy",
    "chown root:weft /etc/weft",
    "chmod 0750 /etc/weft",
];

/// verify-live.sh must assert the referral short-link redirect (HTTP 302 + Location), not only page 200s.
const VERIFY_LIVE: &str = ".github/deploy/verify-live.sh";
const VERIFY_NEEDLES: &[&str] = &[
    "check_referral_redirect",
    "code=smoke-check",
    "/r/${code}",
    "expected 302",
    "/?ref=${code}",
    "--max-redirs 0",
];

/// Runs `bash -n` on every `.sh` script in `.github/deploy/` so syntax errors fail the static checks,
/// and holds install.sh / deploy.yml to packing, validating, reloading and rolling back the Caddyfile.
pub(crate) fn shape(root: &Path) -> Vec<String> {
    let mut problems = bash_syntax(root);
    problems.extend(file_has(root, INSTALL, INSTALL_NEEDLES));
    problems.extend(file_has(root, DEPLOY_YML, DEPLOY_NEEDLES));
    problems.extend(file_has(root, VERIFY_LIVE, VERIFY_NEEDLES));
    problems
}

fn bash_syntax(root: &Path) -> Vec<String> {
    let dir = root.join(DIR);
    let entries = match std::fs::read_dir(&dir) {
        Ok(entries) => entries,
        Err(error) => return vec![format!("{DIR} cannot be read: {error}")],
    };
    let mut scripts = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|ext| ext.to_str()) == Some("sh") {
            scripts.push(path);
        }
    }
    scripts.sort();
    let mut problems = Vec::new();
    for script in scripts {
        let rel = script.strip_prefix(root).unwrap_or(&script).display();
        match Command::new("bash").arg("-n").arg(&script).output() {
            Ok(output) if output.status.success() => {}
            Ok(output) => {
                let stderr = String::from_utf8_lossy(&output.stderr).trim().to_owned();
                problems.push(format!("{rel}: bash -n failed: {stderr}"));
            }
            Err(error) => problems.push(format!("{rel}: could not run bash -n: {error}")),
        }
    }
    problems
}

fn file_has(root: &Path, rel: &str, needles: &[&str]) -> Vec<String> {
    let text = match std::fs::read_to_string(root.join(rel)) {
        Ok(text) => text,
        Err(error) => return vec![format!("{rel} cannot be read: {error}")],
    };
    needles
        .iter()
        .filter(|needle| !text.contains(*needle))
        .map(|needle| format!("{rel}: missing `{needle}` (deploy Caddyfile gate)"))
        .collect()
}

#[cfg(test)]
#[path = "deploy_scripts_tests.rs"]
mod tests;
