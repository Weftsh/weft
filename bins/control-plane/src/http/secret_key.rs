//! `secret_key.status` (decision 0176): where a change of the control plane's secret key stands, for its operator
//! alone. The servers and deployments still under the key before are listed only once the control plane has switched:
//! until then, every one is under the key it seals with, and nothing is due to move.

use axum::extract::{Extension, State};
use axum::routing::get;
use axum::{Json, Router};
use weft_application::key_ring::KeyPhase;
use weft_contracts::{DeploymentOnKeyBefore, ErrorCode, SealedValues, SecretKeyView, ServerOnKeyBefore};
use weft_domain::Caller;
use weft_ports::{KeyId, KeyedRevisions, KeyedServers, ProjectStore};

use super::agent_updates::operator;
use super::failure::Failure;
use crate::rekeying;
use crate::state::{AppState, Stores};

pub(super) fn routes<S: Stores>() -> Router<AppState<S>> {
    Router::new().route("/v1/secret-key", get(status::<S>))
}

async fn status<S: Stores>(
    State(state): State<AppState<S>>,
    Extension(caller): Extension<Caller>,
) -> Result<Json<SecretKeyView>, Failure> {
    operator(&caller)?;
    let Some(keys) = state.secret_keys.clone() else {
        return Ok(Json(SecretKeyView {
            phase: "none".to_owned(),
            key: None,
            next: None,
            before: None,
            values: Vec::new(),
            servers: Vec::new(),
            deployments: Vec::new(),
            may_end: false,
        }));
    };
    let ring = &keys.sealer;
    let phase = ring.phase();
    let standing = rekeying::standing(&state, ring).await.map_err(unavailable)?;
    let values: Vec<SealedValues> = standing
        .iter()
        .filter(|(_, tally)| tally.leaving > 0 || tally.unopenable > 0)
        .map(|(kind, tally)| SealedValues {
            kind: kind.as_str().to_owned(),
            leaving: tally.leaving,
            unopenable: tally.unopenable,
        })
        .collect();
    let (servers, deployments) = match phase {
        KeyPhase::Switched => {
            (servers(&state, ring.using()).await?, deployments(&state, ring.using()).await?)
        }
        KeyPhase::Settled | KeyPhase::Accepting => (Vec::new(), Vec::new()),
    };
    let other = ring.ids().get(1).map(ToString::to_string);
    let may_end = phase == KeyPhase::Switched
        && values.iter().all(|values| values.leaving == 0)
        && servers.is_empty()
        && deployments.is_empty();
    Ok(Json(SecretKeyView {
        phase: phase.as_str().to_owned(),
        key: Some(ring.using().to_string()),
        next: other.clone().filter(|_| phase == KeyPhase::Accepting),
        before: other.filter(|_| phase == KeyPhase::Switched),
        values,
        servers,
        deployments,
        may_end,
    }))
}

/// The servers, offline ones too, that have not called in with a key signed under `using`.
async fn servers<S: Stores>(state: &AppState<S>, using: &KeyId) -> Result<Vec<ServerOnKeyBefore>, Failure> {
    let off = state.servers.servers_off(using).await.map_err(unavailable)?;
    Ok(off
        .into_iter()
        .map(|off| ServerOnKeyBefore { server: off.server.to_string(), team: off.team.to_string() })
        .collect())
}

/// The deployments in service whose app was not given its key under `using`, by their project's team and name. A
/// project removed since is left out: nothing of it serves.
async fn deployments<S: Stores>(
    state: &AppState<S>,
    using: &KeyId,
) -> Result<Vec<DeploymentOnKeyBefore>, Failure> {
    let off = state.deployments.in_service_off(using).await.map_err(unavailable)?;
    let mut deployments = Vec::new();
    for off in off {
        let Some(project) = state.projects.by_id(&off.project).await.map_err(unavailable)? else {
            continue;
        };
        deployments.push(DeploymentOnKeyBefore {
            team: project.team.to_string(),
            project: project.name.to_string(),
            revision: off.revision.to_string(),
        });
    }
    Ok(deployments)
}

fn unavailable(error: impl std::fmt::Display) -> Failure {
    Failure::new(ErrorCode::Unavailable, error.to_string())
}
