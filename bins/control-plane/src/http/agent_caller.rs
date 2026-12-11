//! Who is calling the agent API (decision 0041): a server's own key, which names its team and itself, or the
//! operator's agent token, for an agent they started by hand, which acts for the first team as any server.

use axum::extract::{Request, State};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use weft_contracts::ErrorCode;
use weft_domain::{ServerId, TeamId};

use super::agent::unavailable;
use super::auth::bearer;
use super::failure::Failure;
use super::same;
use super::server_key;
use crate::state::{AppState, Stores};
use weft_ports::{InstallAdmission, InstallKeyStore};

/// The agent behind a request: its team, and its server when its key names one.
#[derive(Debug, Clone)]
pub(super) struct AgentCaller {
    pub(super) team: TeamId,
    /// `None` for the operator's agent token, which may say it is any server.
    pub(super) server: Option<ServerId>,
}

impl AgentCaller {
    /// The server a request acts as: the one it names, which must be the key's own.
    pub(super) fn as_server(&self, named: &str) -> Result<ServerId, Failure> {
        let named =
            ServerId::parse(named).map_err(|e| Failure::new(ErrorCode::InvalidInput, e.to_string()))?;
        match &self.server {
            Some(own) if *own != named => Err(Failure::new(
                ErrorCode::Forbidden,
                format!("this agent's key is {own}'s: it cannot act as {named}"),
            )),
            _ => Ok(named),
        }
    }

    /// The server a request asks for, when it names one; a server's key always asks as itself.
    pub(super) fn asking_as(&self, named: Option<&str>) -> Result<Option<ServerId>, Failure> {
        match (named, &self.server) {
            (Some(named), _) => self.as_server(named).map(Some),
            (None, own) => Ok(own.clone()),
        }
    }
}

/// Agents use their own credentials, so a person's token can never act as a server and the other way round.
pub(super) async fn require_agent<S: Stores>(
    State(state): State<AppState<S>>,
    mut request: Request,
    next: Next,
) -> Response {
    let Some(token) = bearer(request.headers()) else { return refused() };
    let operators = state.agent_token.as_deref().is_some_and(|ours| same(token.as_bytes(), ours.as_bytes()));
    let (caller, called) = if operators {
        (AgentCaller { team: TeamId::first(), server: None }, None)
    } else if let Some(called) = server_key::checked(&state, token) {
        if let Some(refusal) = admitted(&state, &called).await {
            return refusal;
        }
        server_key::record(&state, &called).await;
        let caller = AgentCaller { team: called.key.team.clone(), server: Some(called.key.server.clone()) };
        (caller, Some(called))
    } else {
        return refused();
    };
    request.extensions_mut().insert(caller);
    let mut response = next.run(request).await;
    if let Some(called) = &called {
        server_key::hand_over(called, &mut response);
    }
    response
}

/// Whether a key the control plane signed may still call, and the answer when it may not. A key is never revoked by
/// itself: its server is, when it is removed, destroyed or buried, and is asked after on every call, so a removed
/// server's key stops at once on every control plane. An install key works until the server's own key, which its
/// answers hand over, has been used (decision 0180); the server's own key, used, spends every install key before it.
async fn admitted<S: Stores>(state: &AppState<S>, called: &server_key::Called) -> Option<Response> {
    let (server, team) = (&called.key.server, &called.key.team);
    let Some(stamp) = called.install else {
        return match state.servers.own_key_used(server, team).await {
            Ok(false) => None,
            Ok(true) => Some(removed(server)),
            Err(error) => Some(unavailable(error).into_response()),
        };
    };
    match state.servers.admit(server, team, stamp).await {
        Ok(InstallAdmission::Accepted) => None,
        Ok(InstallAdmission::Retired) => Some(removed(server)),
        Ok(InstallAdmission::Spent) => {
            eprintln!(
                "server keys: {server} of {team} called with an install key its own key has replaced, refused"
            );
            Some(spent(server))
        }
        Err(error) => Some(unavailable(error).into_response()),
    }
}

/// An install key that has done its work: someone holds the server's install files, or the server lost its own key.
fn spent(server: &ServerId) -> Response {
    Failure::new(
        ErrorCode::Unauthorized,
        format!(
            "this install key for {server} has been used: the server has its own key now. If the server lost it, \
             install it again"
        ),
    )
    .into_response()
}

fn removed(server: &ServerId) -> Response {
    Failure::new(
        ErrorCode::Forbidden,
        format!("{server} was removed from its team: Weft no longer answers its agent or hands it anything"),
    )
    .into_response()
}

fn refused() -> Response {
    Failure::new(
        ErrorCode::Unauthorized,
        "send `Authorization: Bearer <key>` with the server's key from its install script, or the operator's \
         WEFT_AGENT_TOKEN",
    )
    .into_response()
}

#[cfg(test)]
#[path = "agent_caller_tests.rs"]
mod tests;
