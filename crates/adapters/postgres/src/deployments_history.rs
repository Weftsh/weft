//! A project's alias with all its deployments, in one statement (`DeploymentStore::history`).

use weft_domain::{ProductionAlias, ProjectId, Revision};
use weft_ports::DeploymentStoreError;

use crate::deployments::{AliasRow, alias, alias_columns, revision_columns};
use crate::deployments_row::{Row, revision, unavailable};
use crate::gathered::{gathered, rows};
use crate::{PgStores, readable};

/// Of the project `$1`. One statement sees one moment, so no removal or promote comes between the two, whichever is named first.
pub(crate) const HISTORY: &str = concat!(
    "SELECT ",
    gathered!(revision_columns!(), "revisions WHERE project = $1", "seq DESC"),
    ", ",
    gathered!(alias_columns!(), "aliases WHERE project = $1", "project"),
);

pub(crate) async fn history(
    stores: &PgStores,
    project: &ProjectId,
) -> Result<(ProductionAlias, Vec<Revision>), DeploymentStoreError> {
    let (revisions, aliases): (Option<String>, Option<String>) =
        sqlx::query_as(HISTORY).bind(project.as_str()).fetch_one(&stores.pool).await.map_err(unavailable)?;
    let aliases: Vec<AliasRow> = rows(aliases.as_deref()).map_err(unavailable)?;
    // Whole, or not at all, as by itself: without it nothing would seem to be in production.
    let alias = aliases.into_iter().next().map(alias).transpose()?.unwrap_or_default();
    Ok((alias, readable(rows::<Row>(revisions.as_deref()).map_err(unavailable)?, revision)))
}

#[cfg(test)]
mod tests {
    use weft_domain::RevisionStatus;
    use weft_ports::{DeploymentStore as _, DeploymentStoreError};
    use weft_testkit::deployment_store::revision;

    use crate::tests::{fresh, run};

    /// What `readable` leaves out, it logs (`rows.rs`).
    #[test]
    fn a_deployment_nobody_can_read_costs_no_other_and_an_alias_nobody_can_fails_it_all() {
        run(async {
            let (stores, ()) = fresh().await;
            let made = ["rev_1", "rev_2"].map(|id| revision(id, "prj_a", RevisionStatus::Ready, 1));
            for one in &made {
                stores.add_revision(one.clone()).await.unwrap();
            }
            let project = &made[0].project;
            let unread = "UPDATE revisions SET promoted_from = 'no id' WHERE id = 'rev_1'";
            sqlx::query(unread).execute(&stores.pool).await.unwrap();
            assert_eq!(stores.history(project).await.unwrap().1, made[1..]);

            let unread = "INSERT INTO aliases (project, current, previous, keep, version) \
                 VALUES ('prj_a', 'no id', '{}', 5, 1)";
            sqlx::query(unread).execute(&stores.pool).await.unwrap();
            let failed = stores.history(project).await;
            assert!(matches!(failed, Err(DeploymentStoreError::Unavailable(_))), "{failed:?}");
            assert_eq!(failed.unwrap_err(), stores.alias(project).await.unwrap_err());
        });
    }
}
