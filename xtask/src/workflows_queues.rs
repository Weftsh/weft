//! What may wait for what between a push to `main` and weft.sh, as `specs/tla/MainDeploys.tla` has it (decision 0264):
//!
//! - a push to `main` ends no CI run that is going: it waits, in the place of an older push that waited;
//! - every commit's build is a queue of its own, so no push ends another commit's;
//! - a Deploy run stands in the queue of deploys only if it will deploy, and none ends the one that is going;
//! - one job at a time asks for what `main`'s newest commit lost, and runs a red CI run again (decisions 0267 and 2195).
//!
//! Each rule names the broken version of the model that it keeps out: a config beside the model that TLC must refuse.

use super::super::{ends_yaml_block, indent, key_value, unquote};
use crate::scan::strip_hash_comments;

/// The `concurrency` of a workflow that is on the way to weft.sh, and why it is that.
struct Queue {
    group: String,
    group_why: &'static str,
    cancels: &'static str,
    cancels_why: &'static str,
}

fn queue_of(name: &str, text: &str) -> Option<Queue> {
    Some(match name {
        "ci.yml" => Queue {
            group: "ci-${{ github.ref }}${{ github.event.pull_request && format('-{0}', \
                    github.event.pull_request.head.sha) || '' }}"
                .to_owned(),
            group_why: "one run at a time on `main`, and one that waits (specs/tla/MainDeploys.tla), and on a pull \
                        request one for each commit (specs/tla/BuildTime.tla)",
            cancels: "${{ github.ref != 'refs/heads/main' }}",
            cancels_why: "a push to `main` must not end the CI run that is going, or nothing goes live until the pushes \
                          stop (specs/tla/MainDeploysMC.must-fail-cancels.cfg)",
        },
        "deploy-build.yml" => Queue {
            group: "deploy-build-${{ github.sha }}".to_owned(),
            group_why: "each commit's build is a queue of its own, or a push takes away the build of a commit CI passes \
                        (specs/tla/MainDeploysMC.must-fail-builds.cfg)",
            cancels: "false",
            cancels_why: "a build that is going is one a deploy waits for (specs/tla/MainDeploysMC.must-fail-builds.cfg)",
        },
        "deploy.yml" => Queue {
            group: only_if(text, "find", "deploy-production", "deploys-nothing"),
            group_why: "a run that deploys nothing, by the `if` of the job `find`, must take no place among the deploys, \
                        or it replaces one that waits (specs/tla/MainDeploysMC.must-fail-queue.cfg)",
            cancels: "false",
            cancels_why: "a deploy that is going must end, or weft.sh gets nothing while pushes come faster than it \
                          (specs/tla/MainDeploysMC.must-fail-supersede.cfg)",
        },
        "main-again.yml" => Queue {
            group: only_if(text, "again", "main-again", "main-again-nothing"),
            group_why: "one job at a time, and none with nothing to do, by the `if` of the job `again`, in the place of \
                        one that waits (specs/tla/MainDeploysMC.cfg)",
            cancels: "false",
            cancels_why: "a job that ends leaves the newer CI run it cancelled as it is \
                          (specs/tla/MainDeploysMC.must-fail-leaves.cfg)",
        },
        _ => return None,
    })
}

/// The group of a workflow whose run takes its place in the queue `group` only when `job`, by its own `if`, will run.
fn only_if(text: &str, job: &str, group: &str, nothing: &str) -> String {
    let asks = value(text, &["jobs", job, "if"])
        .map_or_else(|| format!("<the `if` of its job `{job}`>"), |(_, it)| it);
    format!("${{{{ ({asks}) && '{group}' || format('{nothing}-{{0}}', github.run_id) }}}}")
}

/// Where the workflow `name` lets a run wait for, replace or end another than the model says.
pub(super) fn problems(name: &str, text: &str) -> Vec<(usize, String)> {
    let text = &strip_hash_comments(text);
    let Some(queue) = queue_of(name, text) else { return Vec::new() };
    let block = value(text, &["concurrency"]).map_or(1, |(at, _)| at);
    let mut found = Vec::new();
    for (key, says, why) in [
        ("group", queue.group.as_str(), queue.group_why),
        ("cancel-in-progress", queue.cancels, queue.cancels_why),
    ] {
        let (at, is) = value(text, &["concurrency", key]).unwrap_or((block, String::new()));
        if is != says {
            found.push((at, format!("{why}: under `concurrency:` write `{key}: {says}`")));
        }
    }
    // A job's own queue is one the model does not have.
    found.extend(
        (1..)
            .zip(text.lines())
            .filter(|(_, line)| indent(line) == 4 && key_value(line.trim()).is_some_and(|(key, _)| key == "concurrency"))
            .map(|(at, _)| {
                (
                    at,
                    "a job's own `concurrency` is a queue that specs/tla/MainDeploys.tla does not have: leave the \
                     workflow's as the only one"
                        .to_owned(),
                )
            }),
    );
    found
}

/// The line of the key at `path` and what it says, on one line: also when it is folded over several (`>-`).
fn value(text: &str, path: &[&str]) -> Option<(usize, String)> {
    let mut lines = (1..).zip(text.lines()).peekable();
    let mut found = None;
    for (depth, key) in path.iter().enumerate() {
        let under = depth * 2;
        found = loop {
            let (at, line) = lines.next()?;
            if depth > 0 && ends_yaml_block(line, under - 2) {
                return None;
            }
            if indent(line) == under
                && let Some((_, says)) = key_value(line.trim()).filter(|(named, _)| named == key)
            {
                break Some((at, says));
            }
        };
    }
    let (at, says) = found?;
    if !says.starts_with('>') {
        return Some((at, unquote(says)));
    }
    let deeper = path.len() * 2 - 2;
    let folded: Vec<&str> = lines
        .map(|(_, line)| line)
        .take_while(|line| line.trim().is_empty() || indent(line) > deeper)
        .collect();
    Some((at, folded.join(" ").split_whitespace().collect::<Vec<_>>().join(" ")))
}

#[cfg(test)]
#[path = "workflows_queues_tests.rs"]
mod tests;
