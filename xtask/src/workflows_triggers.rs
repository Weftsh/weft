//! What starts a workflow. One with a `schedule` can be started by hand too: GitHub promises no time for a schedule, and
//! factory-restarts.yml, due every ten minutes, was not run once in its first four hours, with no other way in (#671).
//! And one that starts on a label ends no run for a label that changes nothing: build-time.yml did, and a green pull
//! request counted as failed (#758). Nor does one of a pull request end the run of another of its commits: GitHub starts
//! the runs of two pushes in any order, and the older one's would end the newest commit's (#2184). And no run on `main`
//! ends another that is going: the newer push's clean builds ended the older one's, whose change nobody then measured
//! (#2200).

use super::{ends_yaml_block, indent, key_value, unquote};

const WHY: &str = "has a `schedule` and no `workflow_dispatch`: GitHub starts a schedule hours late or not at all, and then nobody can start the workflow, nor try it. Add `workflow_dispatch:` under `on:`";

const LABELS: &str = "starts on every label, and its `concurrency` ends the run that is going, or with `cancel-in-progress: false` the one that waits, whichever label it was: a check is then cancelled for nothing. Give a label that changes nothing here a group of its own, with `github.event.label.name` in `group:` (build-time.yml does)";

const COMMITS: &str = "starts on a pull request, and its `concurrency` has one group for two of its commits: GitHub starts the runs of two pushes in any order, and the older one's then ends the newest commit's, or with `cancel-in-progress: false` takes its waiting place. Put `${{ github.event.pull_request.head.sha }}` in `group:`; older-runs.yml ends what an older push left, once `workflows:` there and WORKFLOWS in tools/factory/older_runs.py name this one (decision 2184)";

const MAIN: &str = "starts on more than a pull request, and a run of its `concurrency` can end another one on `main`: what the older push's run was to say, nobody then says, and GitHub starts the runs of two pushes in any order. Give each run there a group of its own, with `${{ github.event.pull_request.head.sha || github.run_id }}` in `group:` (build-time.yml does; `github.sha` is the same for a run by hand of the same commit), or, only where a newer run answers for the older one, write `cancel-in-progress: ${{ github.ref != 'refs/heads/main' }}` (ci.yml does): the run that is going then ends by itself, but one that waits still loses its place to the next";

/// What `cancel-in-progress` may say of a workflow that ends no run that is going on `main`: anything else may be true
/// there. One that waits still loses its place to the next, which this does not refuse.
const ENDS_NONE: [&str; 4] =
    ["", "false", "github.ref != 'refs/heads/main'", "github.event_name == 'pull_request'"];

/// What differs between two commits of a pull request.
const OF_A_COMMIT: [&str; 3] = ["github.event.pull_request.head.sha", "github.sha", "github.run_id"];

/// What a value may hang on and still be there for each run of a pull request.
const ALWAYS: [&str; 3] =
    ["github.event.pull_request", "github.event.pull_request.number", "github.event_name == 'pull_request'"];

/// A schedule that nothing can stand in for, and a run that any label, another commit or another push to `main` ends.
pub(super) fn problems(text: &str) -> Vec<(usize, String)> {
    let mut found = schedule(text);
    let groups = groups(text);
    if starts_on_a_label(text) {
        let any = groups.iter().filter(|(_, group, _)| !group.contains("github.event.label.name"));
        found.extend(any.map(|(line, ..)| (*line, LABELS.to_owned())));
    }
    let events = events(text);
    if events.iter().any(|(_, event)| event.starts_with("pull_request")) {
        let one = groups.iter().filter(|(_, group, _)| !keeps_commits_apart(group));
        found.extend(one.map(|(line, ..)| (*line, COMMITS.to_owned())));
    }
    if events.iter().any(|(_, event)| !event.starts_with("pull_request")) {
        let ends = groups
            .iter()
            .filter(|(_, group, cancels)| !ENDS_NONE.contains(&cancels.as_str()) && !own_on_main(group));
        found.extend(ends.map(|(line, ..)| (*line, MAIN.to_owned())));
    }
    found
}

/// Whether a run of it may end another.
#[cfg(test)]
pub(super) fn ends_a_run(text: &str) -> bool {
    !groups(text).is_empty()
}

/// Whether an expression in `group` has another value for each commit of a pull request: the first that `||` chooses
/// from, which hangs on nothing that a run of one may lack.
fn keeps_commits_apart(group: &str) -> bool {
    let within = group.split("${{").skip(1).filter_map(|rest| rest.split("}}").next());
    within.filter_map(|expression| expression.split("||").next()).any(|first| {
        let mut parts = first.rsplit("&&").map(|part| part.trim().trim_matches(['(', ')']).trim());
        let value = parts.next().unwrap_or_default();
        let mut words = value.split(|c: char| !(c.is_alphanumeric() || matches!(c, '_' | '.')));
        let differs = OF_A_COMMIT.contains(&value)
            || (value.starts_with("format(") && words.any(|word| OF_A_COMMIT.contains(&word)));
        differs && parts.all(|part| ALWAYS.contains(&part))
    })
}

/// Whether an expression in `group` is the run's own number for each run that is not of a pull request: what `||` chooses
/// before it is there for a pull request alone.
fn own_on_main(group: &str) -> bool {
    let of_a_pull_request = |choice: &str| {
        let first = choice.split("&&").next().unwrap_or_default().trim();
        let path = first.strip_prefix("github.event.pull_request");
        path.is_some_and(|rest| {
            rest.is_empty()
                || rest.starts_with('.')
                    && rest.chars().all(|c| c.is_alphanumeric() || matches!(c, '_' | '.'))
        }) || matches!(first, "github.head_ref" | "github.event_name == 'pull_request'")
    };
    let within = group.split("${{").skip(1).filter_map(|rest| rest.split("}}").next());
    within
        .filter_map(|expression| expression.split("||").map(str::trim).find(|it| !of_a_pull_request(it)))
        .any(|chosen| {
            let formatted = chosen.strip_prefix("format(").and_then(|rest| rest.strip_suffix(')'));
            let mut values = formatted.unwrap_or(chosen).split(',').map(str::trim);
            values.any(|value| value == "github.run_id")
        })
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

/// The line, the group and the `cancel-in-progress` of each `concurrency`, the workflow's or a job's. Any may end a run: GitHub ends the one that
/// waits when another of its group comes, and `cancel-in-progress: false` only spares the one that is going.
fn groups(text: &str) -> Vec<(usize, String, String)> {
    let plain = crate::scan::strip_hash_comments(text);
    let lines: Vec<&str> = plain.lines().collect();
    let mut found = Vec::new();
    for (at, line) in lines.iter().enumerate() {
        let Some((_, value)) = key_value(line).filter(|(key, _)| unquote(key) == "concurrency") else {
            continue;
        };
        let below = lines.iter().skip(at + 1).take_while(|next| !ends_yaml_block(next, indent(line)));
        let block = std::iter::once(value).chain(below.copied()).collect::<Vec<_>>().join("\n");
        // The group is what comes before `cancel-in-progress:`, or the `group:` after it.
        let (before, cancel) = around(&block, "cancel-in-progress").unwrap_or((&block, ""));
        let (cancel, group) = around(cancel, "group").unwrap_or((cancel, before));
        found.push((at + 1, group.to_owned(), plain_value(cancel)));
    }
    found
}

/// What comes before `key` in a block, and what after its colon, in quotes or not.
fn around<'a>(block: &'a str, key: &str) -> Option<(&'a str, &'a str)> {
    block.match_indices(key).find_map(|(at, _)| {
        let after = block.get(at + key.len()..)?.trim_start_matches(['"', '\'']).trim_start();
        Some((block.get(..at)?, after.strip_prefix(':')?))
    })
}

/// A value without its quotes, the commas and braces about it, and the `${{ }}` of one that is an expression alone.
fn plain_value(value: &str) -> String {
    let value = value.trim_matches(|c: char| c.is_whitespace() || matches!(c, '"' | '\'' | ','));
    let inner = value.strip_prefix("${{").and_then(|rest| rest.split_once("}}")).map(|(inner, _)| inner);
    let plain = inner.unwrap_or_else(|| value.trim_end_matches(['}', ' ', '"', '\'']));
    plain.split_whitespace().collect::<Vec<_>>().join(" ")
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
