//! Where custom domains are kept: which project each answers for.

use std::future::Future;

use weft_domain::{CustomDomain, MOST_DOMAINS, ProjectId};

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum DomainStoreError {
    /// The domain already belongs to a project (this one or another).
    #[error("{domain} already belongs to a project")]
    Taken { domain: CustomDomain, project: ProjectId },
    /// The project that would have the domain already has as many as one may.
    #[error("the project has {MOST_DOMAINS} domains, the most one may have")]
    TooMany,
    #[error("the domain store is unavailable: {0}")]
    Unavailable(String),
}

/// Custom domains, each belonging to at most one project.
///
/// - `add` refuses a domain that already belongs to any project, atomically: two adds racing for one
///   domain leave it with exactly one project. One held already is refused as that whatever the project has.
/// - `add` and `move_to` leave no project with more than `MOST_DOMAINS`, counted as they write, so two adds racing for
///   a project's last place give it to one. A project over it from before keeps what it has.
/// - `remove` says whether the project had the domain; another project's domain is left alone.
/// - `move_to` gives a domain from `from` to `to` only while `from` still holds it, atomically, and says whether it
///   moved: of two moves racing from one holder, one moves it (decision 0182).
/// - `holder` is the project a domain belongs to, found by the domain alone: what a page anyone may open asks by, so it
///   never reads the rest.
/// - `list` returns a project's domains sorted; `all` every domain with its project, sorted by domain, and
///   `of_projects` those of `all` that belong to one of `projects`.
pub trait DomainStore: Send + Sync {
    fn add(
        &self,
        project: &ProjectId,
        domain: &CustomDomain,
    ) -> impl Future<Output = Result<(), DomainStoreError>> + Send;

    fn remove(
        &self,
        project: &ProjectId,
        domain: &CustomDomain,
    ) -> impl Future<Output = Result<bool, DomainStoreError>> + Send;

    fn move_to(
        &self,
        domain: &CustomDomain,
        from: &ProjectId,
        to: &ProjectId,
    ) -> impl Future<Output = Result<bool, DomainStoreError>> + Send;

    fn holder(
        &self,
        domain: &CustomDomain,
    ) -> impl Future<Output = Result<Option<ProjectId>, DomainStoreError>> + Send;

    fn list(
        &self,
        project: &ProjectId,
    ) -> impl Future<Output = Result<Vec<CustomDomain>, DomainStoreError>> + Send;

    fn all(&self) -> impl Future<Output = Result<Vec<(CustomDomain, ProjectId)>, DomainStoreError>> + Send;

    /// The domains of a team's projects, for its servers' routing tables (decision 0162). This reads `all`; a
    /// store that can read only those does so instead.
    fn of_projects(
        &self,
        projects: &[ProjectId],
    ) -> impl Future<Output = Result<Vec<(CustomDomain, ProjectId)>, DomainStoreError>> + Send {
        async move {
            let mut all = self.all().await?;
            all.retain(|(_, project)| projects.contains(project));
            Ok(all)
        }
    }
}
