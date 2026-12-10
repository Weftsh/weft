//! `servers.rotate_key` and `servers.revoke_key` (decision 0070): the SSH key Weft holds for a server it reaches
//! over SSH, replaced without locking Weft out, or forgotten.

use axum::extract::{Path, State};
use axum::{Extension, Json};
use weft_application::{Revoked, Rotated};
use weft_contracts::{KeyRevoked, KeyRotated};
use weft_domain::Caller;

use super::Team;
use super::failure::Failure;
use super::servers::add_key_to;
use crate::state::{AppState, Stores};

/// What to do by hand about a key Weft could not take off a server.
fn by_hand(id: &str, which: &str, line: &str, why: &str) -> String {
    format!(
        "Weft could not take {which} off {id} ({why}): remove this line from ~/.ssh/authorized_keys there:\n  {line}"
    )
}

pub(super) async fn rotate<S: Stores>(
    State(state): State<AppState<S>>,
    Team(team): Team,
    Extension(caller): Extension<Caller>,
    Path(id): Path<String>,
) -> Result<Json<KeyRotated>, Failure> {
    let by = caller.named();
    let ssh = state.ssh(&team, &id, &by, "rotating Weft's SSH key");
    let rotated = state.ssh_key(&ssh).rotate(&team, &id).await?;
    let (public_key, add_key, left) = match rotated {
        Rotated::Done { public_key } => (public_key, None, None),
        Rotated::OldLeft { public_key, old, why } => {
            let left = by_hand(&id, "its old key", &old, &why);
            (public_key, None, Some(left))
        }
        Rotated::ToAdd { public_key } => {
            let connection = state.connect().connection(&team, &id).await?;
            let add = add_key_to(&connection.target, &public_key);
            (public_key, Some(add), None)
        }
    };
    Ok(Json(KeyRotated { id, public_key, add_key, left }))
}

pub(super) async fn revoke<S: Stores>(
    State(state): State<AppState<S>>,
    Team(team): Team,
    Extension(caller): Extension<Caller>,
    Path(id): Path<String>,
) -> Result<Json<KeyRevoked>, Failure> {
    let by = caller.named();
    let ssh = state.ssh(&team, &id, &by, "revoking Weft's SSH key");
    let (taken_off, left) = match state.ssh_key(&ssh).revoke(&team, &id).await? {
        Revoked::Done => (true, None),
        Revoked::Left { line, why } => (false, Some(by_hand(&id, "the key", &line, &why))),
        Revoked::NoneHeld => (false, None),
    };
    Ok(Json(KeyRevoked { id, taken_off, left }))
}
