//! The projects their team stopped, in its servers' routing tables (decision 1829, `TableOf` in
//! `specs/tla/ProjectStop.tla`). A table is worked out as if they ran, and they are taken out of it at the end: that says
//! which hosts each server would serve for them, for its router to say that they are stopped, and leaves an edge server
//! passing their visitors on to the app's own server. Every server of the team is told of each, whatever it has of it.

use weft_contracts::{HostRoute, RouteMove, StoppedProject};
use weft_domain::Project;

/// Takes the routes of those of `projects` that are stopped out of `routes` and `private`, and says of each its stop, with
/// the hosts that `routes` had for it and where an authority's challenges for them go on to (`StoppedProject::keep`). One
/// still arriving is not served here yet, so its hosts are not among them: this server's router would ask for certificates
/// that no authority's challenge reaches it for.
pub(super) fn take_out(
    projects: &[Project],
    routes: &mut Vec<HostRoute>,
    private: &mut Vec<HostRoute>,
) -> Vec<StoppedProject> {
    let stops = projects.iter().filter_map(|project| Some((project, project.stopped.as_ref()?)));
    let mut stopped: Vec<StoppedProject> = stops
        .map(|(project, stop)| StoppedProject {
            project: project.id.to_string(),
            number: stop.number,
            hosts: Vec::new(),
            challenges: Vec::new(),
            starts_with: stop.starts_with.as_ref().map(ToString::to_string),
        })
        .collect();
    routes.retain(|route| {
        let Some(of) = stopped.iter_mut().find(|of| of.project == route.project) else { return true };
        if !matches!(route.moving, Some(RouteMove::Arriving { .. })) {
            of.keep(route.clone());
        }
        false
    });
    private.retain(|route| !stopped.iter().any(|of| of.project == route.project));
    stopped
}

#[cfg(test)]
#[path = "routing_stopped_tests.rs"]
mod tests;
