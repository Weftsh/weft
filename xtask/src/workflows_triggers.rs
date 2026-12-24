//! What starts a workflow. One with a `schedule` can be started by hand too: GitHub promises no time for a schedule, and
//! factory-restarts.yml, due every ten minutes, was not run once in its first four hours, with no other way in (#671).
//! And one that starts on a label ends no run for a label that changes nothing: build-time.yml did, and a green pull
//! request counted as failed (#758).

use super::{ends_yaml_block, indent, key_value, unquote};

const WHY: &str = "has a `schedule` and no `workflow_dispatch`: GitHub starts a schedule hours late or not at all, and then nobody can start the workflow, nor try it. Add `workflow_dispatch:` under `on:`";

const LABELS: &str = "starts on every label, and its `concurrency` ends the run that is going, whichever label it was: a check is then cancelled for nothing, and begun again. Give a label that changes nothing here a group of its own, with `github.event.label.name` in `group:` (build-time.yml does)";

/// A schedule that nothing can stand in for, and a run that any label ends.
pub(super) fn problems(text: &str) -> Vec<(usize, String)> {
    let mut found = schedule(text);
    if starts_on_a_label(text) {
        found.extend(ends_whatever_runs(text).into_iter().map(|line| (line, LABELS.to_owned())));
    }
    found
}

/// Whether `on` names the `labeled` or `unlabeled` of a pull request or an issue.
fn starts_on_a_label(text: &str) -> bool {
    let plain = crate::scan::strip_hash_comments(text);
    let mut within = false;
    plain.lines().any(|line| {
        if ends_yaml_block(line, 0) {
            within = key_value(line).is_some_and(|(key, _)| unquote(key) == "on");
        }
        within
            && line
                .split(|c: char| !(c.is_alphanumeric() || c == '_' || c == '-'))
                .any(|word| matches!(word, "labeled" | "unlabeled"))
    })
}

/// The line of each `concurrency`, the workflow's or a job's, that may end a run and whose group is the same for every
/// label. An expression after `cancel-in-progress` may say yes, so only a plain `false` ends none.
fn ends_whatever_runs(text: &str) -> Vec<usize> {
    let plain = crate::scan::strip_hash_comments(text);
    let lines: Vec<&str> = plain.lines().collect();
    let mut found = Vec::new();
    for (at, line) in lines.iter().enumerate() {
        let Some((_, value)) = key_value(line).filter(|(key, _)| unquote(key) == "concurrency") else {
            continue;
        };
        let below = lines.iter().skip(at + 1).take_while(|next| !ends_yaml_block(next, indent(line)));
        let block = std::iter::once(value).chain(below.copied()).collect::<Vec<_>>().join("\n");
        let (before, cancel) = block.split_once("cancel-in-progress:").unwrap_or((&block, "false"));
        // The group is what comes before it, or the `group:` after it.
        let group = cancel.split_once("group:").map_or(before, |(_, after)| after);
        if !cancel.trim_start().starts_with("false") && !group.contains("github.event.label.name") {
            found.push(at + 1);
        }
    }
    found
}

fn schedule(text: &str) -> Vec<(usize, String)> {
    let events = events(text);
    if events.iter().any(|(_, event)| event == "workflow_dispatch") {
        return Vec::new();
    }
    events
        .into_iter()
        .filter(|(_, event)| event == "schedule")
        .map(|(line, _)| (line, WHY.to_owned()))
        .collect()
}

/// The events the workflow's `on` names, in any of the ways YAML writes them, each with its line.
pub(super) fn events(text: &str) -> Vec<(usize, String)> {
    let mut found = Vec::new();
    let mut within = false;
    let mut first_indent = None;
    for (at, line) in crate::scan::strip_hash_comments(text).lines().enumerate() {
        let named = if ends_yaml_block(line, 0) {
            let on = key_value(line).filter(|(key, _)| unquote(key) == "on");
            within = on.is_some();
            on.map(|(_, value)| value)
        } else if within
            && !line.trim().is_empty()
            && *first_indent.get_or_insert(indent(line)) == indent(line)
        {
            line.split(':').next()
        } else {
            None
        };
        let words = named.unwrap_or_default().split(|c: char| !(c.is_alphanumeric() || c == '_'));
        found.extend(words.filter(|word| !word.is_empty()).map(|word| (at + 1, word.to_owned())));
    }
    found
}

#[cfg(test)]
#[path = "workflows_triggers_tests.rs"]
mod tests;
