//! Deployments named with their projects, many at once, each beside its project's alias (`DeploymentStore::named`).

use std::collections::BTreeSet;

use sqlx::FromRow as _;
use sqlx::postgres::PgRow;
use weft_domain::{ProductionAlias, ProjectId, Revision, RevisionId};
use weft_ports::{DeploymentStoreError, Named};

use crate::deployments::{AliasRow, alias, alias_columns, joined_revision_columns};
use crate::deployments_row::{Row, revision, unavailable};
use crate::rows::Columns as _;
use crate::{PgStores, readable};

/// Those of the pairs `$1` and `$2` name that are there. One statement sees one moment, so no removal or promote comes
/// between a deployment and its alias.
const NAMED: &str = concat!(
    "SELECT ",
    joined_revision_columns!(),
    ", ",
    alias_columns!(),
    " FROM unnest($1::text[], $2::text[]) AS named (project, id)",
    " JOIN revisions r ON r.project = named.project AND r.id = named.id",
    " LEFT JOIN aliases a ON a.project = r.project"
);

pub(crate) async fn named(
    stores: &PgStores,
    named: &BTreeSet<(ProjectId, RevisionId)>,
) -> Result<Named, DeploymentStoreError> {
    let (projects, ids): (Vec<&str>, Vec<&str>) =
        named.iter().map(|(project, id)| (project.as_str(), id.as_str())).unzip();
    let rows =
        sqlx::query(NAMED).bind(projects).bind(ids).fetch_all(&stores.pool).await.map_err(unavailable)?;
    let read = readable(&rows, read);
    Ok(read.into_iter().map(|(r, alias)| ((r.project.clone(), r.id.clone()), (r, alias))).collect())
}

fn read(row: &PgRow) -> Result<(Revision, ProductionAlias), DeploymentStoreError> {
    let revision = revision(Row::from_row(row).map_err(unavailable)?)?;
    Ok((revision, alias_beside(row).map_err(unavailable)?.map(alias).transpose()?.unwrap_or_default()))
}

/// The alias `row` was joined with, if its project has one: every alias has a version.
fn alias_beside(row: &PgRow) -> Result<Option<AliasRow>, String> {
    let Some(version) = row.column("version")? else { return Ok(None) };
    Ok(Some((
        row.column("current")?,
        row.column("previous")?,
        row.column("keep")?,
        version,
        row.column("rolled_back")?,
        row.column("passed_over")?,
    )))
}

#[cfg(test)]
mod tests {
    use weft_domain::RevisionStatus;
    use weft_ports::DeploymentStore as _;
    use weft_testkit::deployment_store::revision;

    use crate::tests::{fresh, run};

    /// What `readable` leaves out, it logs (`rows.rs`).
    #[test]
    fn a_named_deployment_nobody_can_read_or_whose_alias_nobody_can_costs_no_other() {
        run(async {
            let (stores, ()) = fresh().await;
            let made = [("rev_1", "prj_a"), ("rev_2", "prj_b"), ("rev_3", "prj_c")];
            let made = made.map(|(id, of)| revision(id, of, RevisionStatus::Ready, 1));
            for one in &made {
                stores.add_revision(one.clone()).await.unwrap();
            }
            for statement in [
                "UPDATE revisions SET promoted_from = 'no id' WHERE id = 'rev_1'",
                "INSERT INTO aliases (project, current, previous, keep, version) VALUES ('prj_b', 'no id', '{}', 5, 1)",
            ] {
                sqlx::query(statement).execute(&stores.pool).await.unwrap();
            }
            let named = made.map(|one| (one.project, one.id));
            let read = stores.named(&named.clone().into()).await.unwrap();
            assert_eq!(read.keys().collect::<Vec<_>>(), [&named[2]]);
        });
    }
}
