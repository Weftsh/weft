//! What stands of many projects at once: each one's newest deployment and the one in production
//! (`DeploymentStore::standing`), or only which have one there (`DeploymentStore::in_production`), or whose alias names
//! one (`DeploymentStore::promoted`).

use std::collections::BTreeSet;

use weft_domain::ProjectId;
use weft_ports::{DeploymentStoreError, Standing};

use crate::deployments::joined_revision_columns;
use crate::deployments_row::{Row, revision, served_by, stood, unavailable};
use crate::{PgStores, readable};

/// The newest deployment of each of the projects `$1` names, looked up for each: of all its deployments only that is read.
pub(crate) const NEWEST: &str = concat!(
    "SELECT ",
    joined_revision_columns!(),
    " FROM (SELECT DISTINCT unnest($1::text[])) named (project) CROSS JOIN LATERAL ",
    "(SELECT * FROM revisions WHERE project = named.project ORDER BY seq DESC LIMIT 1) r"
);

/// What the alias of each of the projects `$1` names serves: one deployment of each, whatever they deployed before. A
/// macro, so its test can ask for the plan of these very words.
macro_rules! served {
    () => {
        concat!(
            "SELECT ",
            joined_revision_columns!(),
            " FROM aliases a JOIN revisions r ON r.project = a.project AND r.id = a.current",
            " WHERE a.project = ANY($1)"
        )
    };
}

/// Two reads whatever the number of projects.
pub(crate) async fn standing(
    stores: &PgStores,
    projects: &[ProjectId],
) -> Result<Vec<Standing>, DeploymentStoreError> {
    let newest = rows(stores, NEWEST, projects).await?;
    Ok(stood(projects, newest, rows(stores, served!(), projects).await?))
}

/// One read whatever the number of projects.
pub(crate) async fn in_production(
    stores: &PgStores,
    projects: &[ProjectId],
) -> Result<BTreeSet<ProjectId>, DeploymentStoreError> {
    let served = rows(stores, served!(), projects).await?;
    Ok(readable(served, revision).into_iter().map(|revision| revision.project).collect())
}

/// One read of the aliases alone, whatever the number of projects and of what they deployed.
pub(crate) async fn promoted(
    stores: &PgStores,
    projects: &[ProjectId],
) -> Result<BTreeSet<ProjectId>, DeploymentStoreError> {
    let serving = served_by(serving(stores, projects).await?);
    Ok(projects.iter().filter(|project| serving.contains_key(project.as_str())).cloned().collect())
}

/// Each of `projects` whose alias names a deployment, with the id it names.
pub(crate) async fn serving(
    stores: &PgStores,
    projects: &[ProjectId],
) -> Result<Vec<(String, String)>, DeploymentStoreError> {
    let ids: Vec<&str> = projects.iter().map(ProjectId::as_str).collect();
    sqlx::query_as("SELECT project, current FROM aliases WHERE project = ANY($1) AND current IS NOT NULL")
        .bind(ids)
        .fetch_all(&stores.pool)
        .await
        .map_err(unavailable)
}

async fn rows(
    stores: &PgStores,
    asked: &'static str,
    projects: &[ProjectId],
) -> Result<Vec<Row>, DeploymentStoreError> {
    let ids: Vec<&str> = projects.iter().map(ProjectId::as_str).collect();
    sqlx::query_as(asked).bind(ids).fetch_all(&stores.pool).await.map_err(unavailable)
}

#[cfg(test)]
mod tests {
    use weft_domain::ProjectId;
    use weft_ports::DeploymentStore as _;

    use crate::deployments::joined_revision_columns;
    use crate::tests::{fresh, run};

    /// 20 projects of 1,000 deployments each, the newest of each in production.
    const HISTORY: [&str; 4] = [
        "INSERT INTO revisions (id, project, branch, status, created_at, environment) \
         SELECT 'rev_' || p || '_' || n, 'prj_' || p, 'main', 'ready', 1, 'production' \
         FROM generate_series(1, 20) p, generate_series(1, 1000) n",
        "INSERT INTO aliases (project, current, previous, keep, version) \
         SELECT 'prj_' || p, 'rev_' || p || '_1000', '{}', 5, 1 FROM generate_series(1, 20) p",
        "ANALYZE revisions",
        "ANALYZE aliases",
    ];

    fn projects() -> Vec<ProjectId> {
        (1..=20).map(|p| ProjectId::parse(&format!("prj_{p}")).unwrap()).collect()
    }

    /// Once a minute for every team's projects: what they deployed before is not gone through.
    #[test]
    fn what_is_in_production_is_read_without_what_was_there_before() {
        run(async {
            let (stores, ()) = fresh().await;
            for statement in HISTORY {
                sqlx::query(statement).execute(&stores.pool).await.unwrap();
            }
            let ids: Vec<String> = projects().iter().map(ToString::to_string).collect();
            let plan: Vec<String> = sqlx::query_scalar(concat!("EXPLAIN (ANALYZE, BUFFERS) ", served!()))
                .bind(ids)
                .fetch_all(&stores.pool)
                .await
                .unwrap();
            assert!(plan.iter().any(|line| line.contains("revisions_pkey")), "{plan:#?}");
            assert!(!plan.iter().any(|line| line.contains("Seq Scan on revisions")), "{plan:#?}");
            assert_eq!(stores.in_production(&projects()).await.unwrap(), projects().into_iter().collect());
        });
    }

    /// What `readable` leaves out, it logs (`rows.rs`).
    #[test]
    fn a_deployment_in_production_nobody_can_read_is_not_there_and_costs_no_other() {
        run(async {
            let (stores, ()) = fresh().await;
            for statement in HISTORY {
                sqlx::query(statement).execute(&stores.pool).await.unwrap();
            }
            let unread = "UPDATE revisions SET promoted_from = 'no id' WHERE id = 'rev_1_1000'";
            sqlx::query(unread).execute(&stores.pool).await.unwrap();
            let live = stores.in_production(&projects()).await.unwrap();
            assert_eq!(live, projects().into_iter().skip(1).collect());
        });
    }
}
