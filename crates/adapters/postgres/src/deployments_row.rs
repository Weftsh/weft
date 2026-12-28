//! A revision as its row holds it.

use std::collections::HashMap;

use sqlx::Row as _;
use sqlx::postgres::PgRow;
use weft_domain::{GitHubIds, ProjectId, Removed, Revision, RevisionId, RevisionStatus, Running, SmokeTest};
use weft_ports::{DeploymentStoreError, Routed, Standing};

use crate::rows::Named;
use crate::{corrupt, readable, timestamp};

/// Writes a revision.
pub(crate) const ADD: &str = concat!(
    "INSERT INTO revisions (",
    crate::deployments::revision_columns!(),
    ") VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16, $17)"
);

/// One deployment of a project.
pub(crate) const ONE: &str = concat!(
    "SELECT ",
    crate::deployments::revision_columns!(),
    " FROM revisions WHERE project = $1 AND id = $2"
);

/// Writes a deployment's status, and what its build said.
pub(crate) const SET_STATUS: &str = "UPDATE revisions SET status = $3, failure = $4, warnings = $5, \
     commit_sha = COALESCE(commit_sha, $6), commit_message = COALESCE(commit_message, $7) \
     WHERE project = $1 AND id = $2";

/// Writes what a deployment runs.
pub(crate) const SET_RUNNING: &str = "UPDATE revisions SET running = $3 WHERE project = $1 AND id = $2";

/// A struct with a field for each column: there are more than sqlx reads into a tuple. One of a query is read by the
/// columns' names, one gathered as JSON by their order, which is that of `revision_columns!` (decision 0265).
macro_rules! row {
    ($($column:ident: $kept:ty,)*) => {
        #[derive(serde::Deserialize)]
        pub(crate) struct Row {
            $(pub(crate) $column: $kept,)*
        }

        impl sqlx::FromRow<'_, PgRow> for Row {
            fn from_row(row: &PgRow) -> sqlx::Result<Self> {
                Ok(Self { $($column: row.try_get(stringify!($column))?,)* })
            }
        }
    };
}
row! {
    id: String,
    project: String,
    branch: String,
    commit_sha: Option<String>,
    status: String,
    failure: Option<String>,
    warnings: Vec<String>,
    created_at: i64,
    environment: Option<String>,
    running: Option<String>,
    smoke: Option<String>,
    github: Option<String>,
    commit_message: Option<String>,
    promoted_from: Option<String>,
    removed_at: Option<i64>,
    removed_by: Option<String>,
    stops: i64,
}

impl Named for Row {
    fn name(&self) -> String {
        self.id.clone()
    }
}

pub(crate) fn unavailable(error: impl std::fmt::Display) -> DeploymentStoreError {
    DeploymentStoreError::Unavailable(error.to_string())
}

/// What a revision runs, as its column keeps it: JSON, in the domain's own shape.
pub(crate) fn json(running: &Running) -> Result<String, DeploymentStoreError> {
    serde_json::to_string(running).map_err(unavailable)
}

/// How a revision's smoke test went, as its column keeps it: JSON, in the domain's own shape.
pub(crate) fn smoke_json(smoke: &SmokeTest) -> Result<String, DeploymentStoreError> {
    serde_json::to_string(smoke).map_err(unavailable)
}

/// What GitHub said of a revision, as its column keeps it: JSON, in the domain's own shape (decision 0142).
pub(crate) fn github_json(github: &GitHubIds) -> Result<String, DeploymentStoreError> {
    serde_json::to_string(github).map_err(unavailable)
}

pub(crate) fn status_text(status: RevisionStatus) -> &'static str {
    match status {
        RevisionStatus::Building => "building",
        RevisionStatus::Ready => "ready",
        RevisionStatus::Failed => "failed",
        RevisionStatus::Skipped => "skipped",
    }
}

/// What a revision says of itself, or nothing where this release cannot read it. Nothing that serves the revision rests
/// on these, and leaving the revision out would take its app down.
fn facts<T>(id: &str, read: Option<Result<T, serde_json::Error>>) -> Option<T> {
    read?
        .inspect_err(
            |error| tracing::error!(revision = %id, %error, "what a revision says of itself does not read"),
        )
        .ok()
}

pub(crate) fn revision(row: Row) -> Result<Revision, DeploymentStoreError> {
    let Row { id, project, branch, commit_sha, status, failure, warnings, created_at, environment, .. } = row;
    let Row { running, smoke, github, commit_message, promoted_from, removed_at, removed_by, stops, .. } =
        row;
    let bad = |e: &dyn std::fmt::Display| unavailable(corrupt("revisions", e));
    Ok(Revision {
        id: RevisionId::parse(&id).map_err(|e| bad(&e))?,
        project: ProjectId::parse(&project).map_err(|e| bad(&e))?,
        environment: crate::environment(environment.as_deref(), &branch).map_err(|e| bad(&e))?,
        promoted_from: promoted_from.map(|id| RevisionId::parse(&id)).transpose().map_err(|e| bad(&e))?,
        // One nobody can read is no project's number, so that such a deploy is never taken for one asked for since a stop.
        stops: u64::try_from(stops).unwrap_or(u64::MAX),
        branch,
        commit: commit_sha,
        commit_message,
        status: match status.as_str() {
            "building" => RevisionStatus::Building,
            "ready" => RevisionStatus::Ready,
            "failed" => RevisionStatus::Failed,
            "skipped" => RevisionStatus::Skipped,
            other => return Err(bad(&format!("status `{other}`"))),
        },
        failure,
        warnings,
        running: facts(&id, running.map(|json| serde_json::from_str(&json))),
        smoke: facts(&id, smoke.map(|json| serde_json::from_str(&json))),
        github: facts(&id, github.map(|json| serde_json::from_str(&json))),
        created_at: timestamp(created_at),
        removed: removed_at.map(|at| Removed { at: timestamp(at), by: removed_by.unwrap_or_default() }),
    })
}

/// Where each of `projects` stands, in their order, by the rows of the `newest` revision of each and of the one its
/// `production` serves.
pub(crate) fn stood<'a>(
    projects: impl IntoIterator<Item = &'a ProjectId>,
    newest: Vec<Row>,
    production: Vec<Row>,
) -> Vec<Standing> {
    let by_project = |rows: Vec<Row>| -> HashMap<ProjectId, Revision> {
        readable(rows, revision).into_iter().map(|r| (r.project.clone(), r)).collect()
    };
    let (newest, production) = (by_project(newest), by_project(production));
    let stands = |project: &ProjectId| Standing {
        project: project.clone(),
        newest: newest.get(project).cloned(),
        production: production.get(project).cloned(),
    };
    projects.into_iter().map(stands).collect()
}

/// The deployment each alias names, by its project's id, from rows of the two.
pub(crate) fn served_by(aliases: Vec<(String, String)>) -> HashMap<String, RevisionId> {
    let named = readable(aliases, |(project, current)| {
        RevisionId::parse(&current).map(|current| (project, current)).map_err(|e| corrupt("aliases", e))
    });
    named.into_iter().collect()
}

/// What each of `projects` routes, in their order, by the rows of the `ready` builds, newest first, and of what each
/// production's alias names as `serving`, whether or not that build's row reads back. Rows of another project are left out.
pub(crate) fn routed(projects: &[ProjectId], ready: Vec<Row>, serving: Vec<(String, String)>) -> Vec<Routed> {
    let production = served_by(serving);
    let mut by_project: HashMap<ProjectId, Vec<Revision>> = HashMap::new();
    for revision in readable(ready, revision) {
        by_project.entry(revision.project.clone()).or_default().push(revision);
    }
    projects
        .iter()
        .map(|project| Routed {
            project: project.clone(),
            production: production.get(project.as_str()).cloned(),
            ready: by_project.remove(project).unwrap_or_default(),
        })
        .collect()
}
