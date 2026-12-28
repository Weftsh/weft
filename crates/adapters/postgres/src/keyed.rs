//! Which key each server and each revision's app holds (decision 0176), in `servers.keyed` and `revisions.app_key`. What
//! is still on another key is read whole or not at all: an operator retires the old key once these lists are empty.

use weft_domain::{ProjectId, RevisionId, ServerId, TeamId};
use weft_ports::{
    DeploymentStoreError, InService, KeyId, KeyedRevisions, KeyedServers, ServerOnKey, ServerStoreError,
};

use crate::deployments::answers_for_its_branch;
use crate::deployments_row::unavailable as revisions_away;
use crate::servers::unavailable as servers_away;
use crate::{PgStores, corrupt};

fn key_id(table: &str, text: &str) -> Result<KeyId, String> {
    KeyId::parse(text).ok_or_else(|| corrupt(table, format!("a key id that is not one: {text:?}")))
}

/// Every team's deployments in service, by production's alias or a branch's name, whose app is not on the key `$1`. The
/// newest of each branch are found as `newest_routed!` finds them, but going from project to project too, by what was
/// deployed: a project whose row is gone is not left out. Each comes with its key, so none is looked up a second time.
pub(crate) const IN_SERVICE_OFF: &str = concat!(
    "SELECT project, id FROM (",
    "SELECT project, id, app_key FROM revisions",
    " WHERE id = ANY (ARRAY(SELECT current FROM aliases WHERE current IS NOT NULL))",
    " UNION (WITH RECURSIVE branches AS (",
    "(SELECT project, branch, id, app_key FROM revisions WHERE ",
    answers_for_its_branch!(),
    " ORDER BY project, branch, seq DESC LIMIT 1) UNION ALL ",
    "SELECT next.* FROM branches last CROSS JOIN LATERAL ",
    "(SELECT project, branch, id, app_key FROM revisions WHERE (project, branch) > (last.project, last.branch) AND ",
    answers_for_its_branch!(),
    " ORDER BY project, branch, seq DESC LIMIT 1) next) SELECT project, id, app_key FROM branches)",
    ") in_service WHERE app_key IS DISTINCT FROM $1 ORDER BY project, id"
);

/// Which key the server `$1` called with.
pub(crate) const KEY_SERVER: &str = "UPDATE servers SET keyed = $2 WHERE id = $1";
/// Which key the app of the revision `$2` holds.
pub(crate) const KEY_REVISION: &str = "UPDATE revisions SET app_key = $3 WHERE id = $2 AND project = $1";
pub(crate) const REVISION_KEY: &str = "SELECT app_key FROM revisions WHERE id = $2 AND project = $1";

impl KeyedServers for PgStores {
    async fn key_server(&self, server: &ServerId, key: &KeyId) -> Result<bool, ServerStoreError> {
        let done = sqlx::query(KEY_SERVER)
            .bind(server.as_str())
            .bind(key.as_str())
            .execute(&self.pool)
            .await
            .map_err(servers_away)?;
        Ok(done.rows_affected() == 1)
    }

    async fn servers_off(&self, key: &KeyId) -> Result<Vec<ServerOnKey>, ServerStoreError> {
        let rows: Vec<(String, String)> = sqlx::query_as(
            "SELECT id, team FROM servers WHERE standing <> 'retired' AND keyed IS DISTINCT FROM $1 ORDER BY id",
        )
        .bind(key.as_str())
        .fetch_all(&self.pool)
        .await
        .map_err(servers_away)?;
        let bad = |e: &dyn std::fmt::Display| servers_away(corrupt("servers", e));
        // ast-grep-ignore: list-read-fails-whole
        rows.into_iter()
            .map(|(server, team)| {
                let server = ServerId::parse(&server).map_err(|e| bad(&e))?;
                Ok(ServerOnKey { server, team: TeamId::parse(&team).map_err(|e| bad(&e))? })
            })
            .collect()
    }
}

impl KeyedRevisions for PgStores {
    async fn key_revision(
        &self,
        project: &ProjectId,
        revision: &RevisionId,
        key: &KeyId,
    ) -> Result<(), DeploymentStoreError> {
        let done = sqlx::query(KEY_REVISION)
            .bind(project.as_str())
            .bind(revision.as_str())
            .bind(key.as_str())
            .execute(&self.pool)
            .await
            .map_err(revisions_away)?;
        if done.rows_affected() == 0 {
            return Err(DeploymentStoreError::UnknownRevision(revision.clone()));
        }
        Ok(())
    }

    async fn revision_key(
        &self,
        project: &ProjectId,
        revision: &RevisionId,
    ) -> Result<Option<KeyId>, DeploymentStoreError> {
        let row: Option<(Option<String>,)> = sqlx::query_as(REVISION_KEY)
            .bind(project.as_str())
            .bind(revision.as_str())
            .fetch_optional(&self.pool)
            .await
            .map_err(revisions_away)?;
        let text = row.and_then(|(key,)| key);
        text.map(|text| key_id("revisions", &text).map_err(revisions_away)).transpose()
    }

    async fn in_service_off(&self, key: &KeyId) -> Result<Vec<InService>, DeploymentStoreError> {
        let rows: Vec<(String, String)> = sqlx::query_as(IN_SERVICE_OFF)
            .bind(key.as_str())
            .fetch_all(&self.pool)
            .await
            .map_err(revisions_away)?;
        let bad = |e: &dyn std::fmt::Display| revisions_away(corrupt("revisions", e));
        // ast-grep-ignore: list-read-fails-whole
        rows.into_iter()
            .map(|(project, revision)| {
                let project = ProjectId::parse(&project).map_err(|e| bad(&e))?;
                Ok(InService { project, revision: RevisionId::parse(&revision).map_err(|e| bad(&e))? })
            })
            .collect()
    }
}
