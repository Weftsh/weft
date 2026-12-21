//! The team's projects a build may name among its related projects (decision 0167): every other project of the team
//! that has a public address, with its production name and the same branch's preview where one is ready, as Vercel
//! fills `VERCEL_RELATED_PROJECTS`. Which of them the build names is its own `vercel.json`'s to say, read on its
//! server; the claim hands them all, in two reads for the whole team.

use std::collections::BTreeMap;

use weft_domain::{CustomDomain, DeployUrls, OurDomains, Project, ProjectId, RelatedProject};
use weft_ports::{DeploymentStore as _, DomainStore as _};

use super::agent::unavailable;
use super::failure::Failure;
use crate::state::{AppState, Stores};

/// What a build of `branch` of `project` may name among its related projects: the team's other public projects, of
/// `projects`.
pub(super) async fn related<S: Stores>(
    state: &AppState<S>,
    project: &Project,
    projects: &BTreeMap<ProjectId, Project>,
    branch: &str,
) -> Result<Vec<RelatedProject>, Failure> {
    let others: Vec<&Project> =
        projects.values().filter(|other| other.id != project.id && !other.access.private).collect();
    if others.is_empty() {
        return Ok(Vec::new());
    }
    let ids: Vec<ProjectId> = others.iter().map(|other| other.id.clone()).collect();
    let domains = state.custom_domains.of_projects(&ids).await.map_err(unavailable)?;
    let routed = state.deployments.routed(&ids).await.map_err(unavailable)?;
    let ours = OurDomains { platform: &state.domains.platform, previews: &state.domains.previews };
    Ok(others
        .into_iter()
        .map(|other| {
            let own: Vec<CustomDomain> =
                domains.iter().filter(|(_, of)| of == &other.id).map(|(domain, _)| domain.clone()).collect();
            let urls = DeployUrls::of(&other.name, &other.id, branch, &own, ours);
            let mut ready = routed.iter().filter(|routed| routed.project == other.id).flat_map(|r| &r.ready);
            let ready = ready.any(|revision| revision.branch == branch);
            RelatedProject {
                id: other.id.to_string(),
                name: other.name.to_string(),
                imported_from: other.imported_from.clone(),
                production: urls.production,
                preview: ready.then_some(urls.branch),
            }
        })
        .collect())
}
