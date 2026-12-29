//! What is not built while its team has the app stopped (decision 1829): what such a build is refused with, and what a
//! change that would have started one says instead.

use weft_contracts::ErrorCode;
use weft_domain::Project;

use super::failure::Failure;

/// Refuses a build of `project` that would not start it, while it is stopped: its result could not run.
pub(super) fn refuse_stopped(project: &Project) -> Result<(), Failure> {
    let name = &project.name;
    let why = || format!("{name} is stopped: `weft projects start {name}` first");
    project.stopped.as_ref().map_or(Ok(()), |_| Err(Failure::new(ErrorCode::Conflict, why())))
}

/// Why a change to the variables of `project` deploys nothing while it is stopped, and how to have it.
pub(super) fn deploys_no_change(project: &Project) -> Option<String> {
    let why = || format!("{} is stopped. Start it, then deploy to take the change", project.name);
    project.stopped.as_ref().map(|_| why())
}

#[cfg(test)]
#[path = "stopped_deploys_tests.rs"]
mod tests;
