//! Static syntax checks for the production deploy scripts under `.github/deploy/`.

use std::path::Path;
use std::process::Command;

/// Where the deploy scripts live.
pub(crate) const DIR: &str = ".github/deploy";

/// Runs `bash -n` on every `.sh` script in `.github/deploy/` so syntax errors fail the static checks.
pub(crate) fn shape(root: &Path) -> Vec<String> {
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

#[cfg(test)]
#[path = "deploy_scripts_tests.rs"]
mod tests;
