//! Where projects are kept: Postgres in production, memory in tests.

use std::future::Future;

use weft_domain::{AccessPolicy, Project, ProjectId, ProjectSlug, RootDirectory, TeamId};

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ProjectStoreError {
    #[error("the team already has a project called {0}")]
    NameTaken(ProjectSlug),
    #[error("the project store is unavailable: {0}")]
    Unavailable(String),
}

/// Projects, unique by name within a team.
///
/// - `create` refuses a second project with the same name in the same team, atomically: two creates racing
///   for one name leave exactly one project.
/// - `list` returns a team's projects sorted by name.
/// - `set_root` changes a project's root directory (`None`: the repository's root), and says whether the
///   project exists.
/// - `set_access` changes who may open the project's previews (its team members, GitHub organisations,
///   teams and users) and whether production is protected too, and says whether the project exists.
pub trait ProjectStore: Send + Sync {
    fn create(&self, project: Project) -> impl Future<Output = Result<(), ProjectStoreError>> + Send;

    fn find(
        &self,
        team: &TeamId,
        name: &ProjectSlug,
    ) -> impl Future<Output = Result<Option<Project>, ProjectStoreError>> + Send;

    fn list(&self, team: &TeamId) -> impl Future<Output = Result<Vec<Project>, ProjectStoreError>> + Send;

    fn set_root(
        &self,
        project: &ProjectId,
        root: Option<&RootDirectory>,
    ) -> impl Future<Output = Result<bool, ProjectStoreError>> + Send;

    fn set_access(
        &self,
        project: &ProjectId,
        access: &AccessPolicy,
    ) -> impl Future<Output = Result<bool, ProjectStoreError>> + Send;
}
