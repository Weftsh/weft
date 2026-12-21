//! Static checks for shared shell helpers under `tools/lib/`: `bash -n` on every `*.sh`, and every
//! `*_test.sh` must pass (decision 0208). Nothing else ran those smoke tests, so a regression in
//! `prebuilt-bins.sh` could sit green in CI while the helper itself was broken.

use std::path::{Path, PathBuf};
use std::process::Command;

/// Where the shared shell helpers live.
pub(crate) const DIR: &str = "tools/lib";

/// What is wrong with the scripts in `DIR`: syntax errors, or a failing `*_test.sh`.
pub(crate) fn shape(root: &Path) -> Vec<String> {
    let mut problems = bash_syntax(root);
    problems.extend(run_tests(root));
    problems
}

fn list_scripts(root: &Path) -> Result<Vec<PathBuf>, String> {
    let dir = root.join(DIR);
    let entries = std::fs::read_dir(&dir).map_err(|error| format!("{DIR} cannot be read: {error}"))?;
    let mut scripts = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|ext| ext.to_str()) == Some("sh") {
            scripts.push(path);
        }
    }
    scripts.sort();
    Ok(scripts)
}

fn bash_syntax(root: &Path) -> Vec<String> {
    let scripts = match list_scripts(root) {
        Ok(scripts) => scripts,
        Err(error) => return vec![error],
    };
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

fn run_tests(root: &Path) -> Vec<String> {
    let scripts = match list_scripts(root) {
        Ok(scripts) => scripts,
        Err(error) => return vec![error],
    };
    let mut problems = Vec::new();
    for script in scripts {
        let name = script.file_name().and_then(|n| n.to_str()).unwrap_or("");
        if !name.ends_with("_test.sh") {
            continue;
        }
        let rel = script.strip_prefix(root).unwrap_or(&script).display();
        match Command::new("bash").arg(&script).current_dir(root).output() {
            Ok(output) if output.status.success() => {}
            Ok(output) => {
                let stdout = String::from_utf8_lossy(&output.stdout).trim().to_owned();
                let stderr = String::from_utf8_lossy(&output.stderr).trim().to_owned();
                let mut detail = format!("{rel}: exited with {}", output.status);
                if !stdout.is_empty() {
                    detail.push_str("\n    stdout: ");
                    detail.push_str(&stdout);
                }
                if !stderr.is_empty() {
                    detail.push_str("\n    stderr: ");
                    detail.push_str(&stderr);
                }
                problems.push(detail);
            }
            Err(error) => problems.push(format!("{rel}: could not run: {error}")),
        }
    }
    problems
}

#[cfg(test)]
#[path = "tools_lib_tests.rs"]
mod tests;
