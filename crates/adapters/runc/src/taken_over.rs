//! A container an earlier runtime recorded and this one takes over: held to its limits again, and its network refusing
//! what a network made now refuses.

use crate::runtime::RuncRuntime;
use crate::{held_to, network, service_commands, services};

/// Whether container `id` runs on, brought up to what one made now is held to. Not where its pasta still maps a replaced
/// binary: it is stopped, for the agent to start it again with the new one (decision 0207).
pub(crate) fn runs_on(runtime: &RuncRuntime, id: &str) -> bool {
    let current = !network::pasta_binary_replaced(&runtime.bundle(id));
    if current {
        stop_left_command(runtime, id);
        bring_up_to_date(runtime, id);
    } else {
        let (project, revision, process) = named(id);
        tracing::warn!(
            project,
            revision,
            process,
            "pasta was upgraded under an app; stopping so it starts again with the new binary (decision 0207)"
        );
    }
    current
}

/// Stops what is left of a command an earlier runtime ran in `id`, where that is a service.
fn stop_left_command(runtime: &RuncRuntime, id: &str) {
    if services::is_one(&runtime.bundle(id))
        && let Err(error) = service_commands::end(runtime, id, service_commands::STOPPED)
    {
        tracing::error!(service = id, error, "a service runs on, and a command left in it does too");
    }
}

/// Holds container `id` to its limits again, and has its network refuse what one made now refuses.
fn bring_up_to_date(runtime: &RuncRuntime, id: &str) {
    let (project, revision, process) = named(id);
    if let Err(error) = held_to::restore(runtime, id) {
        tracing::error!(
            project,
            revision,
            process,
            error,
            "an app runs on, but could not be held to its limits again"
        );
    }
    if let Err(error) = network::refuse_again(&runtime.bundle(id), runtime.host.root) {
        tracing::error!(
            project,
            revision,
            process,
            error,
            "an app runs on, but its network could not refuse metadata again"
        );
    }
}

/// An app's process as a line names it, from its container's id (`<project>.<revision>.<process>`).
fn named(id: &str) -> (&str, &str, &str) {
    let (project, rest) = id.split_once('.').unwrap_or((id, ""));
    let (revision, process) = rest.split_once('.').unwrap_or((rest, ""));
    (project, revision, process)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_app_is_named_by_its_project_its_revision_and_its_process() {
        assert_eq!(named("prj_1.rev_2.web.2"), ("prj_1", "rev_2", "web.2"));
        assert_eq!(named("left"), ("left", "", ""), "nothing of an id is lost");
    }
}
