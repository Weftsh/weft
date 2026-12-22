//! Seals for what a server keeps in its team's bucket (decision 0227): the control plane's signature that it is what
//! a server of that app kept there, without which no server runs it or builds from it.

use axum::extract::rejection::JsonRejection;
use axum::extract::{Extension, Json, State};
use weft_contracts::ErrorCode;
use weft_contracts::seals::{Seal, SealRequest};
use weft_domain::JobId;
use weft_domain::kept::{Contents, KeptObject};

use super::agent_caller::AgentCaller;
use super::failure::Failure;
use crate::state::{AppState, Stores};

/// The keys whose seals count: the one it signs with, first, and the other it holds while its secret key changes
/// (decision 0176), as a server's routing table names them.
pub(super) fn keys<S: Stores>(state: &AppState<S>) -> Vec<String> {
    match &state.secret_keys {
        Some(keys) => keys.signer.public_keys(),
        None => vec![state.signer.public_key()],
    }
}

/// Seals an object a server is about to keep in its team's bucket (decision 0227), so whichever server reads it
/// back knows it for what was kept: for a server that serves the app it is of, or built it, and for no other. Whose
/// project or deployment it is not is refused in the same words, so a server learns nothing of another team's.
pub(super) async fn seal<S: Stores>(
    State(state): State<AppState<S>>,
    Extension(agent): Extension<AgentCaller>,
    body: Result<Json<SealRequest>, JsonRejection>,
) -> Result<Json<Seal>, Failure> {
    let Json(asked) = body?;
    let server = agent.as_server(&asked.server)?;
    let invalid = |why: &str| Failure::new(ErrorCode::InvalidInput, why.to_owned());
    let object = KeptObject::at(&asked.object)
        .ok_or_else(|| invalid("what a server keeps to run or build from again is all that is sealed"))?;
    let contents = Contents::new(&asked.sha256, asked.bytes)
        .ok_or_else(|| invalid("sha256 is 64 lowercase hexadecimal digits"))?;
    let job = asked.job.as_deref().map(JobId::parse).transpose().map_err(|e| invalid(&e.to_string()))?;
    let project = state.projects().by_id(object.project()).await?.filter(|p| p.team == agent.team);
    let may = match project {
        Some(project) => state.builds().may_keep(&project, &object, &server, job.as_ref()).await?,
        None => false,
    };
    if !may {
        let why = format!("{} is not {server}'s to keep: it neither runs nor built it", object.key());
        return Err(Failure::new(ErrorCode::Forbidden, why));
    }
    Ok(Json(Seal::of(&object, &contents, |message| state.signer.sign(message))))
}

#[cfg(test)]
#[path = "seals_tests.rs"]
mod tests;
