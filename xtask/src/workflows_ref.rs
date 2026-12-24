//! A workflow that another one's run starts says which commit it reads: with no `ref`, `actions/checkout` takes the
//! newest `main`, which has moved on when a second merge comes close behind. Live run 51214482691 held one deploy's
//! pages against the next one's expectations that way, and was red over a site that was fine.

use super::super::triggers::events;
use super::jobs;

const WHY: &str = "checks out no `ref` in a workflow started by `workflow_run`: that is the newest main, not the commit the run before it was about. Name the commit (live.yml takes it from the Deploy run's name)";

/// Each checkout that leaves its commit to chance.
pub(super) fn problems(text: &str) -> Vec<(usize, String)> {
    let text = crate::scan::strip_hash_comments(text);
    if !events(&text).iter().any(|(_, event)| event == "workflow_run") {
        return Vec::new();
    }
    jobs(&text)
        .into_iter()
        .flat_map(|job| job.steps)
        .filter(|step| step.uses.as_deref().is_some_and(|uses| uses.starts_with("actions/checkout@")))
        .filter(|step| !step.with.iter().any(|(key, value)| key == "ref" && !value.is_empty()))
        .map(|step| (step.line, WHY.to_owned()))
        .collect()
}

#[cfg(test)]
#[path = "workflows_ref_tests.rs"]
mod tests;
