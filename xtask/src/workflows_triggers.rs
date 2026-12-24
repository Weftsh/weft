//! What starts a workflow. One with a `schedule` can be started by hand too: GitHub promises no time for a schedule, and
//! factory-restarts.yml, due every ten minutes, was not run once in its first four hours, with no other way in (#671).

use super::{ends_yaml_block, indent, key_value, unquote};

const WHY: &str = "has a `schedule` and no `workflow_dispatch`: GitHub starts a schedule hours late or not at all, and then nobody can start the workflow, nor try it. Add `workflow_dispatch:` under `on:`";

/// A schedule that nothing can stand in for.
pub(super) fn problems(text: &str) -> Vec<(usize, String)> {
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
