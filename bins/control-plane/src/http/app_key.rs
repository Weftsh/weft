//! An app's own key through a change of the secret key (decision 0176): a build is given its app's key under the key
//! its revision records, or the key now used, which it then records; a job is delivered under the key production's
//! revision was given, so an app built before the switch keeps taking its jobs.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use weft_application::AppKeys;
use weft_application::key_ring::KeyPhase;
use weft_domain::{AppKey, ProjectId, RevisionId};
use weft_ports::{DeploymentStore, KeyedRevisions, MessageAuth};

use super::agent::unavailable;
use super::failure::Failure;
use crate::state::{AppState, Stores};

/// Gives a build of `revision` its app's key, where the API is and its project's name (decision 0057).
pub(super) async fn give<S: Stores>(
    state: &AppState<S>,
    revision: (&ProjectId, &RevisionId),
    env: &mut BTreeMap<String, String>,
    key: &AppKey,
) -> Result<(), Failure> {
    let Some(keys) = &state.secret_keys else {
        AppKeys { auth: state.app_keys.as_ref() }.give(env, key, &state.public_url);
        return Ok(());
    };
    let (project, revision) = revision;
    let recorded = state.deployments.revision_key(project, revision).await.map_err(unavailable)?;
    let keyed = keys.app_keys.for_build(recorded.as_ref());
    // Recorded before the build is handed its key, so the key a running app holds is always one its revision names.
    if recorded.as_ref() != Some(&keyed.id) {
        state.deployments.key_revision(project, revision, &keyed.id).await.map_err(unavailable)?;
    }
    AppKeys { auth: keyed.key.as_ref() }.give(env, key, &state.public_url);
    Ok(())
}

/// What each of `projects`' jobs are delivered under: the key its production's revision was given. Read only while
/// the secret key changes: a settled control plane signs every app's key under its one key.
pub(super) async fn delivered_under<S: Stores>(
    state: &AppState<S>,
    projects: BTreeSet<&ProjectId>,
) -> Result<BTreeMap<ProjectId, Arc<dyn MessageAuth>>, Failure> {
    let mut under = BTreeMap::new();
    let Some(keys) = state.secret_keys.as_ref().filter(|keys| keys.phase() != KeyPhase::Settled) else {
        return Ok(under);
    };
    for project in projects {
        let alias = state.deployments.alias(project).await.map_err(unavailable)?;
        let recorded = match alias.current() {
            Some(revision) => state.deployments.revision_key(project, revision).await.map_err(unavailable)?,
            None => None,
        };
        under.insert(project.clone(), Arc::clone(&keys.app_keys.given(recorded.as_ref()).key));
    }
    Ok(under)
}
