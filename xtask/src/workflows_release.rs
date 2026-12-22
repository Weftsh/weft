//! Release workflow graph: Linux publish must not wait on macOS CLI builds (decision 0216;
//! run 50930661479 cancelled `publish` after `macos-latest` sat in queue).

use super::Job;

const WHY: &str =
    "Linux agent/router/control-plane publish must not wait on macos-latest (decision 0216; run 50930661479)";

/// Problems in `release.yml` beyond the shared workflow rules.
pub(super) fn release_problems(name: &str, text: &str) -> Vec<(usize, String)> {
    if name != "release.yml" && name != "release.yaml" {
        return Vec::new();
    }
    let jobs = super::jobs(text);
    let mut found = Vec::new();
    found.extend(missing_jobs(&jobs));
    found.extend(publish_graph(&jobs));
    found.extend(attach_graph(&jobs));
    found.extend(macos_targets(text));
    found
}

fn missing_jobs(jobs: &[Job]) -> Vec<(usize, String)> {
    let mut found = Vec::new();
    if !jobs.iter().any(|j| j.name == "publish") {
        found.push((1, format!("release.yml has no `publish` job: {WHY}")));
    }
    if !jobs.iter().any(|j| j.name == "build-macos") {
        found.push((1, format!("release.yml has no `build-macos` job: {WHY}")));
    }
    if !jobs.iter().any(|j| j.name == "publish-macos") {
        found.push((
            1,
            format!(
                "release.yml has no `publish-macos` job that attaches CLI builds after Linux publish: {WHY}"
            ),
        ));
    }
    found
}

fn publish_graph(jobs: &[Job]) -> Vec<(usize, String)> {
    let mut found = Vec::new();
    let Some(publish) = jobs.iter().find(|j| j.name == "publish") else {
        return found;
    };
    if let Some(build_macos) = jobs.iter().find(|j| j.name == "build-macos")
        && !mentions_macos(build_macos)
    {
        found.push((
            build_macos.line,
            format!("`build-macos` must run on macos-latest (or say so in its body): {WHY}"),
        ));
    }
    for needed in &publish.needs {
        let Some(dep) = jobs.iter().find(|j| j.name == *needed) else {
            found.push((publish.line, format!("`publish` needs unknown job `{needed}`")));
            continue;
        };
        if dep.name == "build-macos" || mentions_macos(dep) {
            found.push((publish.line, format!("`publish` must not need `{needed}`: {WHY}")));
        }
    }
    if !publish.needs.iter().any(|n| n == "build-linux") {
        found.push((
            publish.line,
            format!(
                "`publish` must need `build-linux` so the Linux release waits only on Linux builds: {WHY}"
            ),
        ));
    }
    if !publish.needs.iter().any(|n| n == "dashboard") {
        found.push((publish.line, "`publish` must need `dashboard` (control-plane archives pack it)".into()));
    }
    found
}

fn attach_graph(jobs: &[Job]) -> Vec<(usize, String)> {
    let mut found = Vec::new();
    if let Some(publish_macos) = jobs.iter().find(|j| j.name == "publish-macos") {
        if !publish_macos.needs.iter().any(|n| n == "publish") {
            found.push((
                publish_macos.line,
                "`publish-macos` must need `publish` so it attaches to the Linux release".into(),
            ));
        }
        if !publish_macos.needs.iter().any(|n| n == "build-macos") {
            found.push((publish_macos.line, "`publish-macos` must need `build-macos`".into()));
        }
    }
    if let Some(npm) = jobs.iter().find(|j| j.name == "npm") {
        if npm.needs.iter().any(|n| n == "build-macos" || n == "publish-macos") {
            found.push((npm.line, format!("`npm` must not wait on macOS CLI jobs: {WHY}")));
        }
        if !npm.needs.iter().any(|n| n == "publish") {
            found.push((npm.line, "`npm` must need `publish` (after the Linux release)".into()));
        }
    }
    found
}

fn macos_targets(text: &str) -> Vec<(usize, String)> {
    let mut found = Vec::new();
    if builds_intel_mac_cli(text) {
        found.push((
            1,
            format!("release.yml must not build x86_64-apple-darwin (Apple Silicon CLI only): {WHY}"),
        ));
    }
    if !text.contains("aarch64-apple-darwin") {
        found.push((1, format!("release.yml must build aarch64-apple-darwin: {WHY}")));
    }
    // `sh tools/release/extend-sums.sh` ignores the bash shebang; dash rejects `<<<` / `\xNN` (PR #121).
    // Do not substring-match `sh tools/…` inside `bash tools/…`.
    if text.lines().any(|line| {
        let t = line.trim();
        !t.starts_with('#') && invokes_extend_sums_with_sh(t)
    }) {
        found.push((
            1,
            format!(
                "release.yml must invoke extend-sums.sh with `bash`, not `sh` (dash rejects its bashisms): {WHY}"
            ),
        ));
    }
    if text.contains("extend-sums.sh") && !text.contains("bash tools/release/extend-sums.sh") {
        found.push((1, format!("release.yml must run `bash tools/release/extend-sums.sh`: {WHY}")));
    }
    found
}

/// True when a workflow line runs extend-sums under plain `sh` (not `bash`).
fn invokes_extend_sums_with_sh(line: &str) -> bool {
    let Some(at) = line.find("tools/release/extend-sums.sh") else {
        return false;
    };
    let before = line[..at].trim_end();
    before.ends_with(" sh") || before == "sh" || before.ends_with(";sh") || before.ends_with("|sh")
}

/// A line that would ship or build an Intel Mac CLI (not a comment or a `! grep` guard).
fn builds_intel_mac_cli(text: &str) -> bool {
    text.lines().any(|line| {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            return false;
        }
        // `! grep … x86_64-apple-darwin` asserts the name is absent from SHA256SUMS; that is fine.
        if trimmed.contains("! grep") || trimmed.contains("'! grep") || trimmed.contains("\"! grep") {
            return false;
        }
        trimmed.contains("x86_64-apple-darwin")
    })
}

fn mentions_macos(job: &Job) -> bool {
    job.runs_on.iter().any(|r| r.contains("macos-latest")) || job.body.contains("macos-latest")
}

#[cfg(test)]
#[path = "workflows_release_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "extend_sums_tests.rs"]
mod extend_sums_tests;
