//! Release workflow graph: Linux publish must not wait on macOS CLI builds (decision 0216;
//! run 50930661479 cancelled `publish` after `macos-latest` sat in queue). After decision 0215 the
//! Linux path is `build-linux` → `pack` → `sign` → `publish`; macOS is added after `publish`, and
//! replaces nothing that is out.

use super::Job;

const WHY: &str =
    "Linux agent/router/control-plane publish must not wait on macos-latest (decision 0216; run 50930661479)";

/// Problems in `release.yml` beyond the shared workflow rules, and in any workflow that changes a release.
pub(super) fn release_problems(name: &str, text: &str) -> Vec<(usize, String)> {
    let mut found = replaces_what_is_out(text);
    if name != "release.yml" && name != "release.yaml" {
        return found;
    }
    let jobs = super::jobs(text);
    found.extend(missing_jobs(&jobs));
    found.extend(asks_first(&jobs));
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

/// The first job asks for the section of the release before this one, and nothing is built until it has (decision
/// 0110): 0.1.10 and 0.1.11 were released from branches that nobody merged back into `main`.
fn asks_first(jobs: &[Job]) -> Vec<(usize, String)> {
    let mut found = Vec::new();
    let asks = |job: &Job| {
        job.steps.iter().any(|step| {
            !step.continue_on_error
                && step.run.as_ref().is_some_and(|run| run.contains("tools/lib/release-before.sh"))
        })
    };
    if !jobs.iter().any(|job| job.name == "check" && asks(job)) {
        found.push((
            1,
            "release.yml's `check` job must run tools/lib/release-before.sh, or a release announces again what the \
             one before it shipped (decision 0110)"
                .into(),
        ));
    }
    for job in jobs.iter().filter(|job| job.name != "check" && job.needs.is_empty()) {
        found.push((
            job.line,
            format!("`{}` must need `check`, which refuses before anything is built", job.name),
        ));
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
    found
}

/// A line that takes away or replaces a file of a release that is out. An agent fetches `SHA256SUMS`, its signature and
/// its archive one after the other, and says of one it cannot check that its server cannot run the release, which halts
/// the rollout for every server (decision 0069). GitHub swaps nothing: `--clobber` deletes a file and uploads it again.
/// Without it `gh` refuses a name that is out, so what comes later comes under a name of its own.
fn replaces_what_is_out(text: &str) -> Vec<(usize, String)> {
    (1..)
        .zip(text.lines())
        .filter(|(_, line)| {
            !line.trim().starts_with('#')
                && ["--clobber", "gh release delete"].iter().any(|replaces| line.contains(replaces))
        })
        .map(|(at, _)| {
            (
                at,
                "replaces or removes a file of a release that is out, which an agent fetching it meanwhile takes for a \
                 release it cannot run: add a file under a name of its own (decision 0216)"
                    .to_owned(),
            )
        })
        .collect()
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
