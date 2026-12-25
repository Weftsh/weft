//! What `app_key.get` shows of one project, in one statement (decision 0265, `crate::gathered`): how often production's key
//! was rotated, what production serves, and the key that was given.

use weft_domain::{ProductionKey, ProjectSlug, Revision, RevisionId, TeamId};
use weft_ports::AppKeyStoreError;

use crate::PgStores;
use crate::app_keys::{generation, read, rotation_columns, unavailable};
use crate::deployments::{AliasRow, alias, alias_columns, revision_columns};
use crate::deployments_row::{Row, revision};
use crate::gathered::{gathered, of_the_project, rows};

/// Production's key of a project of a team, and what production serves.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ProjectKey {
    pub production: ProductionKey,
    pub serves: Option<RevisionId>,
    /// The deployment `serves` names, where the project has it.
    pub revision: Option<Revision>,
    /// The generation `serves` was given, where one is recorded.
    pub given: Option<u32>,
}

/// The deployment the project's production serves.
macro_rules! served {
    () => {
        concat!("(SELECT current FROM aliases WHERE ", of_the_project!("$2"), ")")
    };
}

pub(crate) const PAGE: &str = concat!(
    "SELECT EXISTS (SELECT 1 FROM projects WHERE team = $1 AND name = $2), ",
    gathered!(rotation_columns!(), concat!("app_key_rotations WHERE ", of_the_project!("$2")), "project"),
    ", ",
    gathered!(alias_columns!(), concat!("aliases WHERE ", of_the_project!("$2")), "project"),
    ", ",
    gathered!(
        revision_columns!(),
        concat!("revisions WHERE ", of_the_project!("$2"), " AND id = ", served!()),
        "id"
    ),
    ", ",
    gathered!(
        "generation",
        concat!("app_key_given WHERE ", of_the_project!("$2"), " AND revision = ", served!()),
        "revision"
    ),
);

/// In the order `PAGE` selects them.
type Gathered = (bool, Option<String>, Option<String>, Option<String>, Option<String>);

/// The one row there can be, if it is there.
fn one<R: serde::de::DeserializeOwned>(gathered: Option<&str>) -> Result<Option<R>, AppKeyStoreError> {
    Ok(rows(gathered).map_err(unavailable)?.pop())
}

impl PgStores {
    /// How the production key of `team`'s project called `name` stands, as it all stood at one moment: whole, or not at
    /// all, as a row left out would say of a key what is not so. None where the team has no such project.
    pub async fn project_key(
        &self,
        team: &TeamId,
        name: &ProjectSlug,
    ) -> Result<Option<ProjectKey>, AppKeyStoreError> {
        let (found, rotated, serving, served, given): Gathered = sqlx::query_as(PAGE)
            .bind(team.as_str())
            .bind(name.as_str())
            .fetch_one(&self.pool)
            .await
            .map_err(unavailable)?;
        if !found {
            return Ok(None);
        }
        let serving = one::<AliasRow>(serving.as_deref())?.map(alias).transpose().map_err(unavailable)?;
        let kept = |(kept,): (i64,)| generation("app_key_given", kept);
        Ok(Some(ProjectKey {
            production: one(rotated.as_deref())?.map(read).transpose()?.unwrap_or_default(),
            serves: serving.and_then(|alias| alias.current().cloned()),
            revision: one::<Row>(served.as_deref())?.map(revision).transpose().map_err(unavailable)?,
            given: one(given.as_deref())?.map(kept).transpose()?,
        }))
    }
}

#[cfg(test)]
#[path = "project_key_tests.rs"]
mod tests;
