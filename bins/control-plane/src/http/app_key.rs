//! An app's own key through a change of the secret key (decision 0176) and a rotation of production's (decision
//! 0187): a build is given its app's key under the key its revision records, or the key now used, which it then
//! records, and of the generation its revision was given; a job is delivered with the key production's revision
//! was given, under the key it was signed with, so an app built before either change keeps taking its jobs; and a
//! production key is taken only while its generation is the project's.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use axum::response::{IntoResponse, Response};
use weft_application::key_ring::KeyPhase;
use weft_application::{AppKeys, KeyedProject, ProjectError};
use weft_contracts::ErrorCode;
use weft_domain::{AppKey, EnvTarget, ProjectId, ProjectSlug, RevisionId, TeamId};
use weft_ports::{KeyedRevisions, MessageAuth};

use super::agent::unavailable;
use super::failure::Failure;
use crate::state::{AppState, Stores};

/// Gives a build of `revision`, for `project` named `name`, its app's key, where the API is and its project's name
/// (decision 0057).
pub(super) async fn give<S: Stores>(
    state: &AppState<S>,
    (team, name): (&TeamId, &ProjectSlug),
    (project, revision): (&ProjectId, &RevisionId),
    environment: EnvTarget,
    env: &mut BTreeMap<String, String>,
) -> Result<(), Failure> {
    let keyed = KeyedProject { team, id: project, name };
    let key = state.production_keys().for_build(keyed, revision, environment).await.map_err(unavailable)?;
    let Some(keys) = &state.secret_keys else {
        AppKeys { auth: state.app_keys.as_ref() }.give(env, &key, &state.public_url);
        return Ok(());
    };
    let recorded = state.deployments.revision_key(project, revision).await.map_err(unavailable)?;
    let keyed = keys.app_keys.for_build(recorded.as_ref());
    // Recorded before the build is handed its key, so the key a running app holds is always one its revision names.
    if recorded.as_ref() != Some(&keyed.id) {
        state.deployments.key_revision(project, revision, &keyed.id).await.map_err(unavailable)?;
    }
    AppKeys { auth: keyed.key.as_ref() }.give(env, &key, &state.public_url);
    Ok(())
}

/// What one project's jobs are delivered with: the key its production's revision was given, and, while the secret
/// key changes, the key that key was signed under.
pub(super) struct DeliveredWith {
    pub(super) key: AppKey,
    pub(super) under: Option<Arc<dyn MessageAuth>>,
}

/// What each of `projects`, named as `here` names them, has its jobs delivered with: the key of the revision that its
/// production `serves`, as the claim's look read it. That is not read here: by now the jobs are claimed, each at the cost
/// of an attempt, and the look left out an app whose row does not read back. One whose key does not read back is left out
/// here, and the log says so: its jobs spend this attempt, as none is signed with a key that is guessed, and those of the
/// others go out.
pub(super) async fn delivered_with<S: Stores>(
    state: &AppState<S>,
    team: &TeamId,
    (here, serves): (&BTreeMap<ProjectId, ProjectSlug>, &BTreeMap<ProjectId, RevisionId>),
    projects: BTreeSet<&ProjectId>,
) -> BTreeMap<ProjectId, DeliveredWith> {
    let mut with = BTreeMap::new();
    for project in projects {
        let Some(name) = here.get(project) else { continue };
        match one_delivered_with(state, KeyedProject { team, id: project, name }, serves.get(project)).await {
            Ok(its) => _ = with.insert(project.clone(), its),
            Err(error) => {
                tracing::warn!(%project, error, "an app's jobs are not delivered: its key cannot be read");
            }
        }
    }
    with
}

/// The same of one project, whose production serves `serves`; or why that cannot be read.
async fn one_delivered_with<S: Stores>(
    state: &AppState<S>,
    keyed: KeyedProject<'_>,
    serves: Option<&RevisionId>,
) -> Result<DeliveredWith, String> {
    let key = state.production_keys().for_delivery(keyed, serves).await.map_err(|e| e.to_string())?;
    // Read only while the secret key changes: a settled control plane signs every app's key under its one key.
    let Some(keys) = state.secret_keys.as_ref().filter(|keys| keys.phase() != KeyPhase::Settled) else {
        return Ok(DeliveredWith { key, under: None });
    };
    let recorded = match serves {
        Some(revision) => {
            state.deployments.revision_key(keyed.id, revision).await.map_err(|e| e.to_string())?
        }
        None => None,
    };
    Ok(DeliveredWith { key, under: Some(Arc::clone(&keys.app_keys.given(recorded.as_ref()).key)) })
}

/// Whether `key`, which the control plane signed, is still taken: a production key only while its generation is
/// its project's (decision 0187). A key of a project since removed is left to the operation, which finds nothing.
pub(super) async fn taken<S: Stores>(state: &AppState<S>, key: &AppKey) -> Result<(), Response> {
    if key.environment != EnvTarget::Production {
        return Ok(());
    }
    let project = match state.projects().get(&key.team, key.project.as_str()).await {
        Ok(project) => project,
        Err(ProjectError::NotFound(_)) => return Ok(()),
        Err(error) => return Err(Failure::from(error).into_response()),
    };
    match state.production_keys().check(&project.id, key).await {
        Ok(Ok(())) => Ok(()),
        Ok(Err(refused)) => Err(Failure::new(ErrorCode::Unauthorized, refused.to_string()).into_response()),
        Err(error) => Err(unavailable(error).into_response()),
    }
}
