//! A workflow that another one's run starts says which commit it reads: with no `ref`, `actions/checkout` takes the
//! newest `main`, which has moved on when a second merge comes close behind. Live run 51214482691 held one deploy's
//! pages against the next one's expectations that way, and was red over a site that was fine.

use super::{ends_yaml_block, jobs, key_value, unquote};

const WHY: &str = "checks out no `ref` in a workflow started by `workflow_run`: that is the newest main, not the commit the run before it was about. Name the commit (live.yml takes it from the Deploy run's name)";

/// Each checkout that leaves its commit to chance.
pub(super) fn problems(text: &str) -> Vec<(usize, String)> {
    if !started_by_a_run(text) {
        return Vec::new();
    }
    jobs(text)
        .into_iter()
        .flat_map(|job| job.steps)
        .filter(|step| step.uses.as_deref().is_some_and(|uses| uses.starts_with("actions/checkout@")))
        .filter(|step| !step.with.iter().any(|(key, value)| key == "ref" && says_something(value)))
        .map(|step| (step.line, WHY.to_owned()))
        .collect()
}

fn says_something(value: &str) -> bool {
    !value.is_empty() && !value.starts_with('#')
}

/// Whether `workflow_run` is among what the workflow's `on` names, in any of the ways YAML writes it.
fn started_by_a_run(text: &str) -> bool {
    let mut within = false;
    text.lines().any(|line| {
        let line = line.split(" #").next().unwrap_or_default();
        if ends_yaml_block(line, 0) {
            within = key_value(line).is_some_and(|(key, _)| unquote(key) == "on");
        }
        let mut words = line.split(|c: char| !(c.is_alphanumeric() || c == '_'));
        within && !line.trim().starts_with('#') && words.any(|word| word == "workflow_run")
    })
}

#[cfg(test)]
#[path = "workflows_ref_tests.rs"]
mod tests;
