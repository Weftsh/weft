//! Static gate: no `*.py` under `tools/` may use what Python 3.10 brought. A Mac's own python3 is 3.9, and only the
//! `mac` job ran those scripts there; when that runner never came, Linux stayed green with `zip(..., strict=True)`
//! (decision 1570, the fix in e3da1a28). The checker refuses newer syntax by how 3.9 reads the source, and a short list of
//! newer library calls that still parse.

use std::path::{Path, PathBuf};
use std::process::Command;

/// The checker, held next to this file so a change to it rebuilds xtask.
const CHECKER: &str = include_str!("tools_python_check.py");

/// What is wrong with the Python under `tools/` at `root`: syntax or APIs newer than 3.9.
pub(crate) fn shape(root: &Path) -> Vec<String> {
    let files = match list_python(root) {
        Ok(files) if files.is_empty() => return Vec::new(),
        Ok(files) => files,
        Err(error) => return vec![error],
    };
    found_by("tools_python_check.py", CHECKER, root, &files)
}

/// What the program `checker`, whose file is `name`, prints of `files`: a problem on each line.
pub(crate) fn found_by(name: &str, checker: &str, root: &Path, files: &[PathBuf]) -> Vec<String> {
    let relative: Vec<String> =
        files.iter().map(|path| path.strip_prefix(root).unwrap_or(path).display().to_string()).collect();
    match Command::new("python3").args(["-B", "-c", checker]).args(&relative).current_dir(root).output() {
        Ok(output) => {
            let stdout = String::from_utf8_lossy(&output.stdout);
            let stderr = String::from_utf8_lossy(&output.stderr);
            let mut problems: Vec<String> =
                stdout.lines().map(str::trim).filter(|line| !line.is_empty()).map(str::to_owned).collect();
            if !output.status.success() && problems.is_empty() {
                let detail = stderr.trim();
                problems.push(if detail.is_empty() {
                    format!("python3 -c {name} failed with {}", output.status)
                } else {
                    format!("python3 -c {name} failed: {detail}")
                });
            }
            problems
        }
        Err(error) => vec![format!("could not run python3 for {name}: {error}")],
    }
}

/// Every `*.py` under `tools/`, sorted by path.
pub(crate) fn list_python(root: &Path) -> Result<Vec<PathBuf>, String> {
    let dir = root.join("tools");
    if !dir.is_dir() {
        return Ok(Vec::new());
    }
    let mut files = Vec::new();
    collect_python(&dir, &mut files)?;
    files.sort();
    Ok(files)
}

fn collect_python(dir: &Path, files: &mut Vec<PathBuf>) -> Result<(), String> {
    let entries =
        std::fs::read_dir(dir).map_err(|error| format!("{} cannot be read: {error}", dir.display()))?;
    let mut entries: Vec<_> = entries.flatten().collect();
    entries.sort_by_key(std::fs::DirEntry::path);
    for entry in entries {
        let path = entry.path();
        if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
            collect_python(&path, files)?;
            continue;
        }
        if path.extension().and_then(|ext| ext.to_str()) == Some("py") {
            files.push(path);
        }
    }
    Ok(())
}

#[cfg(test)]
#[path = "tools_python_tests.rs"]
mod tests;
