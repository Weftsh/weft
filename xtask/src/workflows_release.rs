//! Release workflow graph: Linux publish must not wait on macOS CLI builds (decision 0216;
//! run 50930661479 cancelled `publish` after `macos-latest` sat in queue). After decision 0215 the
//! Linux path is `build-linux` → `pack` → `sign` → `publish`; macOS attaches after `publish`.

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
    for (name, why) in [
        ("publish", format!("release.yml has no `publish` job: {WHY}")),
        ("build-linux", format!("release.yml has no `build-linux` job: {WHY}")),
        ("build-macos", format!("release.yml has no `build-macos` job: {WHY}")),
        (
            "publish-macos",
            format!(
                "release.yml has no `publish-macos` job that attaches CLI builds after Linux publish: {WHY}"
            ),
        ),
        ("pack", "`pack` must exist so Linux archives are made before signing (decision 0215)".into()),
        ("sign", "`sign` must exist so the release key stays off build/pack jobs (decision 0215)".into()),
    ] {
        if !jobs.iter().any(|j| j.name == name) {
            found.push((1, why));
        }
    }
    found
}

fn publish_graph(jobs: &[Job]) -> Vec<(usize, String)> {
    let mut found = Vec::new();
    if let Some(build_macos) = jobs.iter().find(|j| j.name == "build-macos")
        && !mentions_macos(build_macos)
    {
        found.push((
            build_macos.line,
            format!("`build-macos` must run on macos-latest (or say so in its body): {WHY}"),
        ));
    }
    if let Some(pack) = jobs.iter().find(|j| j.name == "pack") {
        if !pack.needs.iter().any(|n| n == "build-linux") {
            found.push((
                pack.line,
                format!("`pack` must need `build-linux` so Linux archives wait only on Linux builds: {WHY}"),
            ));
        }
        if !pack.needs.iter().any(|n| n == "dashboard") {
            found.push((pack.line, "`pack` must need `dashboard` (control-plane archives pack it)".into()));
        }
        for needed in &pack.needs {
            if let Some(dep) = jobs.iter().find(|j| j.name == *needed)
                && (dep.name == "build-macos" || mentions_macos(dep))
            {
                found.push((pack.line, format!("`pack` must not need `{needed}`: {WHY}")));
            }
        }
    }
    if let Some(sign) = jobs.iter().find(|j| j.name == "sign")
        && !sign.needs.iter().any(|n| n == "pack")
    {
        found.push((sign.line, "`sign` must need `pack` (decision 0215)".into()));
    }
    let Some(publish) = jobs.iter().find(|j| j.name == "publish") else {
        return found;
    };
    for needed in &publish.needs {
        let Some(dep) = jobs.iter().find(|j| j.name == *needed) else {
            found.push((publish.line, format!("`publish` needs unknown job `{needed}`")));
            continue;
        };
        if dep.name == "build-macos" || mentions_macos(dep) {
            found.push((publish.line, format!("`publish` must not need `{needed}`: {WHY}")));
        }
    }
    if !publish.needs.iter().any(|n| n == "sign") {
        found.push((
            publish.line,
            format!("`publish` must need `sign` so the Linux release waits on signed Linux sums: {WHY}"),
        ));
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
    // `sh … extend-sums.sh` ignores the bash shebang; dash rejects `<<<` / `\xNN` (PR #121).
    if text.lines().any(|line| {
        let t = line.trim();
        !t.is_empty() && !t.starts_with('#') && invokes_extend_sums_with_sh(t)
    }) {
        found.push((
            1,
            format!(
                "release.yml must invoke extend-sums.sh with `bash`, not `sh` (dash rejects its bashisms): {WHY}"
            ),
        ));
    }
    let invokes_with_bash = text.lines().any(|line| {
        let t = line.trim();
        !t.is_empty() && !t.starts_with('#') && t.contains("bash tools/release/extend-sums.sh")
    });
    let mentions_script = text.lines().any(|line| {
        let t = line.trim();
        !t.is_empty() && !t.starts_with('#') && t.contains("tools/release/extend-sums.sh")
    });
    if mentions_script && !invokes_with_bash {
        found.push((1, format!("release.yml must run `bash tools/release/extend-sums.sh`: {WHY}")));
    }
    found
}

/// True when a workflow line runs extend-sums under plain `sh` (not `bash`).
fn invokes_extend_sums_with_sh(line: &str) -> bool {
    let Some(at) = line.find("tools/release/extend-sums.sh") else {
        return false;
    };
    // Drop a leading `./` (or similar) so `sh ./tools/…` looks like `sh` then the script.
    let before = line[..at].trim_end().trim_end_matches(['.', '/']).trim_end();
    // `bash tools/…` ends with `bash`, not `sh`. Catch `/bin/sh`, `sh -e`, `sh ./tools/…`, bare `sh`.
    let tokens: Vec<&str> = before.split_whitespace().collect();
    if tokens.last().is_some_and(|last| *last == "bash" || last.ends_with("/bash")) {
        return false;
    }
    // Flags between `sh` and the script: `sh -e`, `sh -eu`, …
    let Some(sh_at) = tokens.iter().rposition(|t| *t == "sh" || t.ends_with("/sh")) else {
        return false;
    };
    tokens.get(sh_at + 1..).is_some_and(|rest| rest.iter().all(|t| t.starts_with('-')))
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
