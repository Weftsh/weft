//! How a project's deploy paths are kept in the projects table (decision 2505): each as it was written, in its order.

use weft_domain::{DeployPaths, ProjectId};
use weft_ports::ProjectStoreError;

use crate::PgStores;
use crate::projects_fields::changed;
use crate::rows::Columns;

/// A project's deploy paths from its row: none, on which every push deploys, where this release cannot read them.
pub(crate) fn kept<R: Columns>(row: &R) -> DeployPaths {
    row.column::<Vec<String>>("deploy_paths").map(|kept| DeployPaths::from_kept(&kept)).unwrap_or_default()
}

/// Keeps `paths` in place of the list `project` had; false for a project there is none of.
pub(crate) async fn set(
    stores: &PgStores,
    project: &ProjectId,
    paths: &DeployPaths,
) -> Result<bool, ProjectStoreError> {
    let write = sqlx::query("UPDATE projects SET deploy_paths = $2 WHERE id = $1");
    changed(write.bind(project.as_str()).bind(paths.paths()), stores).await
}
