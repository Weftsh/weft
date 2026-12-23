//! Static checks for the shared helpers under `tools/lib/` and the factory's scripts under `tools/factory/`: `bash -n` on
//! every `*.sh`, and every `*_test.sh` and `*_test.py` must pass (decision 0208). Nothing else ran those smoke tests, so a
//! regression in `prebuilt-bins.sh` could sit green in CI while the helper itself was broken.

use std::path::{Path, PathBuf};
use std::process::Command;

/// Where scripts with tests beside them live.
const DIRS: [&str; 2] = ["tools/lib", "tools/factory"];

/// What is wrong with the scripts in `DIRS`: syntax errors, or a failing test.
pub(crate) fn shape(root: &Path) -> Vec<String> {
    let mut problems = bash_syntax(root);
    problems.extend(run_tests(root));
    problems
}

fn list_scripts(root: &Path, extensions: &[&str]) -> Result<Vec<PathBuf>, String> {
    let mut scripts = Vec::new();
    for dir in DIRS {
        let entries =
            std::fs::read_dir(root.join(dir)).map_err(|error| format!("{dir} cannot be read: {error}"))?;
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().and_then(|ext| ext.to_str()).is_some_and(|ext| extensions.contains(&ext)) {
                scripts.push(path);
            }
        }
    }
    scripts.sort();
    Ok(scripts)
}

fn bash_syntax(root: &Path) -> Vec<String> {
    let scripts = match list_scripts(root, &["sh"]) {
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
    let scripts = match list_scripts(root, &["sh", "py"]) {
        Ok(scripts) => scripts,
        Err(error) => return vec![error],
    };
    let told = match what_git_tells_a_hook() {
        Ok(names) => names,
        Err(error) => return vec![error],
    };
    let mut problems = Vec::new();
    for script in scripts {
        let name = script.file_name().and_then(|n| n.to_str()).unwrap_or("");
        // `-B`: no `__pycache__` beside the scripts, which other checks would read.
        let with: &[&str] = if name.ends_with("_test.sh") {
            &["bash"]
        } else if name.ends_with("_test.py") {
            &["python3", "-B"]
        } else {
            continue;
        };
        let rel = script.strip_prefix(root).unwrap_or(&script).display();
        let mut test = Command::new("env");
        test.args(with).arg(&script).current_dir(root);
        match apart_from_the_commit(&mut test, &told).output() {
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

/// The variables by which git tells a hook, and all it starts, which repository and index a commit is being made in.
fn what_git_tells_a_hook() -> Result<Vec<String>, String> {
    let output = Command::new("git")
        .args(["rev-parse", "--local-env-vars"])
        .output()
        .map_err(|error| format!("git rev-parse could not run: {error}"))?;
    if !output.status.success() {
        return Err(format!("git rev-parse --local-env-vars exited with {}", output.status));
    }
    Ok(String::from_utf8_lossy(&output.stdout).lines().map(str::to_owned).collect())
}

/// `test` without those variables. The commit hook runs these tests, and git heeds a variable before the folder it runs in:
/// a test that made a repository of its own wrote to the one being committed to. `git commit -a` then failed with "invalid
/// object", and in a linked worktree the test's own commit landed on the branch.
fn apart_from_the_commit<'a>(test: &'a mut Command, told: &[String]) -> &'a mut Command {
    for name in told {
        test.env_remove(name);
    }
    test
}

#[cfg(test)]
#[path = "tools_lib_tests.rs"]
mod tests;
