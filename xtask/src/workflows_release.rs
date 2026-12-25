//! Release workflow graph: Linux publish must not wait on macOS CLI builds (decision 0216;
//! run 50930661479 cancelled `publish` after `macos-latest` sat in queue). After decision 0215 the
//! Linux path is `build-linux` → `pack` → `sign` → `publish`; macOS is added after `publish`, and
//! replaces nothing that is out. One version is released by one run at a time, and the name of a run says what it is for,
//! which GitHub's API gives in no other way.

use super::super::{ends_yaml_block, key_value, unquote};
use super::Job;

#[path = "workflows_try.rs"]
mod tried;

#[path = "workflows_release_commit.rs"]
mod commit;

const WHY: &str =
    "Linux agent/router/control-plane publish must not wait on macos-latest (decision 0216; run 50930661479)";

/// The group of a Release run: its version's, or its own when it rehearses (`Group` in `specs/tla/ReleaseRuns.tla`).
const GROUP: &str = "${{ inputs.rehearse && format('rehearse-{0}', github.run_id) || format('release-{0}', inputs.version) }}";

/// Problems in `release.yml` beyond the shared workflow rules, and in any workflow that changes a release.
pub(super) fn release_problems(name: &str, text: &str) -> Vec<(usize, String)> {
    let mut found = replaces_what_is_out(text);
    found.extend(run_name(name, text));
    if name != "release.yml" && name != "release.yaml" {
        return found;
    }
    let jobs = super::jobs(text);
    found.extend(one_run_a_version(text));
    found.extend(missing_jobs(&jobs));
    found.extend(asks_first(&jobs));
    found.extend(publish_graph(&jobs));
    found.extend(attach_graph(&jobs));
    found.extend(tried::problems(&jobs));
    found.extend(commit::problems(&jobs));
    found.extend(macos_targets(text));
    found
}

/// What the workflow says under `key` at its top level, and the line it is on.
fn top<'a>(text: &'a str, key: &str) -> Option<(usize, &'a str)> {
    (1..).zip(text.lines()).filter(|(_, line)| ends_yaml_block(line, 0)).find_map(|(at, line)| {
        key_value(line).filter(|(named, _)| *named == key).map(|(_, value)| (at, value))
    })
}

/// A run whose name does not say what it is for. Whoever reads GitHub's list of runs, a person or a script, has nothing
/// else to go by: the API gives no run's inputs, and the commit it shows for a deploy or a release is `main` as it was
/// when the run was made (run 51223929110).
fn run_name(name: &str, text: &str) -> Option<(usize, String)> {
    let named = match name {
        "release.yml" => "${{ inputs.rehearse && 'Rehearse' || 'Release' }} ${{ inputs.version }} at ${{ inputs.commit || github.sha }}".to_owned(),
        "heavy.yml" => "Heavy suites: ${{ inputs.suites }}".to_owned(),
        "deploy.yml" => {
            let commit = text.lines().find_map(|line| line.trim().strip_prefix("DEPLOY_SHA:"));
            format!("Deploy {}", commit.unwrap_or("<what DEPLOY_SHA is>").trim())
        }
        _ => return None,
    };
    let (at, says) = top(text, "run-name").unwrap_or((1, ""));
    (unquote(says) != named).then(|| {
        (at, format!("`run-name` must be `{named}`: the lists of runs say in no other way what a run is for"))
    })
}

/// A release that does not wait for the run of its version that is going, waits for any other, or ends one. Each is a
/// `must-fail` config of `specs/tla/ReleaseRuns.tla`.
fn one_run_a_version(text: &str) -> Vec<(usize, String)> {
    let text = crate::scan::strip_hash_comments(text);
    let mut found = Vec::new();
    let at = top(&text, "concurrency").map_or(1, |(at, _)| at);
    let group = text
        .lines()
        .skip(at)
        .take_while(|line| !ends_yaml_block(line, 0))
        .find_map(|line| line.trim().strip_prefix("group:"));
    if group.is_none_or(|group| unquote(group.trim()) != GROUP) {
        found.push((
            at,
            format!(
                "release.yml's `concurrency` must have the group `{GROUP}`: one run at a time for a version, which waits \
                 for no other version's and for no rehearsal (specs/tla/ReleaseRuns.tla)"
            ),
        ));
    }
    for (at, line) in (1..).zip(text.lines()) {
        let cancels =
            line.split_once("cancel-in-progress:").and_then(|(_, value)| value.split([',', '}']).next());
        if cancels.is_some_and(|value| value.trim() != "false") {
            found.push((
                at,
                "ends a run that is going, which may be publishing: `cancel-in-progress` must be false \
                 (specs/tla/ReleaseRuns.tla)"
                    .to_owned(),
            ));
        }
    }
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

#[cfg(test)]
#[path = "workflows_first_job_tests.rs"]
mod first_job;

#[cfg(test)]
#[path = "workflows_mac_tests.rs"]
mod mac;
