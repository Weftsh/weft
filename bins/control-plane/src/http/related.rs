//! The team's projects a build may name among its related projects (decision 0167): every other project of the team
//! that has a public address, with its production name and the same branch's preview where one is ready, as Vercel
//! fills `VERCEL_RELATED_PROJECTS`. Which of them the build names is its own `vercel.json`'s to say, read on its
//! server; the claim hands them all.

use std::collections::BTreeMap;

use weft_adapter_postgres::JobDetails;
use weft_domain::{CustomDomain, DeployUrls, OurDomains, Project, ProjectId, RelatedProject};

/// The domains of `project`.
pub(super) fn domains_of(details: &JobDetails, project: &ProjectId) -> Vec<CustomDomain> {
    details.domains.iter().filter(|(_, of)| of == project).map(|(domain, _)| domain.clone()).collect()
}

/// What a build of `branch` of `project` may name among its related projects: the team's other public projects, of
/// `projects`.
pub(super) fn related(
    details: &JobDetails,
    project: &Project,
    projects: &BTreeMap<ProjectId, Project>,
    branch: &str,
    ours: OurDomains<'_>,
) -> Vec<RelatedProject> {
    let others = projects.values().filter(|other| other.id != project.id && !other.access.private);
    let one = |other: &Project| {
        let urls = DeployUrls::of(&other.name, &other.id, branch, &domains_of(details, &other.id), ours);
        let mut ready =
            details.routed.iter().filter(|routed| routed.project == other.id).flat_map(|r| &r.ready);
        let ready = ready.any(|revision| revision.branch == branch);
        RelatedProject {
            id: other.id.to_string(),
            name: other.name.to_string(),
            imported_from: other.imported_from.clone(),
            production: urls.production,
            preview: ready.then_some(urls.branch),
        }
    };
    others.map(one).collect()
}
