//! Who is calling the agent API (decision 0041): a server's own key, which names its team and itself, or the
//! operator's agent token, for an agent they started by hand, which acts for the first team as any server.

use axum::extract::{Request, State};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use weft_contracts::ErrorCode;
use weft_domain::{ServerId, ServerReach, TeamId, Timestamp};

use super::agent::unavailable;
use super::auth::bearer;
use super::call_signature;
use super::failure::Failure;
use super::same;
use super::server_key;
use crate::claim_places::goes_first_with_news;
use crate::state::{AppState, Stores};
use weft_ports::{InstallAdmission, InstallKeyStore, OwnAdmission, ServerStore};

/// The reports an agent sends only once it has taken its routing table, beside its next claim, one of each kind at a
/// time: each says that its server is there, as the claim does (decision 1416). With the share full a claim may wait
/// longer than a minute, and a server that works would read offline meanwhile. **Not** its log lines, its hygiene, its
/// deliveries and the table itself: an agent that cannot take its table sends those too, and its server is to read
/// offline (`agent::only_a_release`).
const SIGNS_OF_ITS_SERVER: [&str; 3] = ["/v1/agent/metrics", "/v1/agent/disk", weft_contracts::APPS_ROUTE.1];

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

    /// `as_server`, for a word kept of that server and shown to its team. The operator's token, which may name any
    /// server, does not speak for another team's: a wrong id in an `agent.env` copied by hand would otherwise put
    /// that team's server among the first team's, or keep its own agent's words out.
    pub(super) async fn speaking_for<S: Stores>(
        &self,
        state: &AppState<S>,
        named: &str,
    ) -> Result<ServerId, Failure> {
        let named = self.as_server(named)?;
        if self.server.is_none() {
            let owner = state.servers.team_of(&named).await.map_err(unavailable)?;
            if owner.is_some_and(|team| team != self.team) {
                let why = format!("{named} is another team's server: this agent cannot act for it");
                return Err(Failure::new(ErrorCode::Forbidden, why));
            }
        }
        Ok(named)
    }

    /// The server a request asks for, when it names one; a server's key always asks as itself.
    pub(super) fn asking_as(&self, named: Option<&str>) -> Result<Option<ServerId>, Failure> {
        match (named, &self.server) {
            (Some(named), _) => self.as_server(named).map(Some),
            (None, own) => Ok(own.clone()),
        }
    }
}

/// Agents use their own credentials, so a person's token can never act as a server and the other way round. A key the
/// control plane signed for a server also needs the call signed with the key pair its agent keeps, once one is bound to
/// the server (decision 0181); the operator's token stays theirs alone.
pub(super) async fn require_agent<S: Stores>(
    State(state): State<AppState<S>>,
    request: Request,
    next: Next,
) -> Response {
    let Some(token) = bearer(request.headers()).map(str::to_owned) else { return refused() };
    let operators =
        state.also_let_in.agent_token.as_deref().is_some_and(|ours| same(token.as_bytes(), ours.as_bytes()));
    let (mut request, caller, called) = if operators {
        goes_first_with_news(&state, request.uri().path(), &TeamId::first());
        (request, AgentCaller { team: TeamId::first(), server: None }, None)
    } else if let Some(called) = server_key::checked(&state, &token) {
        let (request, presented) =
            match call_signature::presented(request, state.clock.now().as_millis()).await {
                Ok(read) => read,
                Err(refusal) => return refusal,
            };
        // Its key alone says whose it is, so before anything is asked.
        goes_first_with_news(&state, request.uri().path(), &called.key.team);
        let there = SIGNS_OF_ITS_SERVER.contains(&request.uri().path()).then(|| state.clock.now());
        if let Some(refusal) = admitted(&state, &called, presented.as_deref(), there).await {
            return refusal;
        }
        if let Some(refusal) = super::api_limits::hold_server(&state, &called.key.server) {
            return refusal;
        }
        server_key::record(&state, &called).await;
        let caller = AgentCaller { team: called.key.team.clone(), server: Some(called.key.server.clone()) };
        (request, caller, Some(called))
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
/// server's key stops at once on every control plane. An install key works for the agent whose key pair its first call
/// bound; the server's own key, signed with that pair, spends every older install key (decisions 0180, 0181). A server
/// with no pair bound yet, installed before call keys, calls unsigned until its agent first signs. An admitted call that
/// shows its server is there says so at `there`, in the same step: a trip of its own would cost the reports' share one.
async fn admitted<S: Stores>(
    state: &AppState<S>,
    called: &server_key::Called,
    presented: Option<&str>,
    there: Option<Timestamp>,
) -> Option<Response> {
    let (server, team) = (&called.key.server, &called.key.team);
    let Some(stamp) = called.install else {
        return match state.servers.own_key_used(server, team, presented, there).await {
            Ok(OwnAdmission::Admitted) => None,
            Ok(OwnAdmission::Retired) => Some(removed(server)),
            Ok(refused @ (OwnAdmission::Unsigned | OwnAdmission::OtherKey)) => {
                Some(not_its_agent(server, team, refused))
            }
            Err(error) => Some(unavailable(error).into_response()),
        };
    };
    let Some(key) = presented else { return Some(unsigned_install(server, team)) };
    match state.servers.admit(server, team, stamp, key, there).await {
        Ok(InstallAdmission::Accepted) => None,
        Ok(InstallAdmission::Retired) => Some(removed(server)),
        Ok(InstallAdmission::Spent) => {
            tracing::warn!(%server, %team, "called with an install key its own key has replaced, refused");
            Some(spent(server))
        }
        Ok(InstallAdmission::Taken) => {
            tracing::warn!(
                %server,
                %team,
                "called with an install key another agent's key pair took first, refused: someone else may hold a copy \
                 of the install. Install the server again, or put a new one in its place where Weft made it in a cloud \
                 account"
            );
            Some(taken(server))
        }
        Err(error) => Some(unavailable(error).into_response()),
    }
}

/// How Weft is put on `server` again. A call refused here has not shown it is the server's, so it is not told how Weft
/// reaches that server.
fn either_way(server: &ServerId) -> String {
    format!("{}.", ServerReach::newest_agent_either_way(server.as_str()))
}

/// The server's own key, from a call not signed by the key pair bound to the server: someone holding a copy of the key,
/// or the agent of an install since replaced.
fn not_its_agent(server: &ServerId, team: &TeamId, refused: OwnAdmission) -> Response {
    let how = if refused == OwnAdmission::Unsigned { "unsigned" } else { "signed with another key pair" };
    tracing::warn!(%server, %team, how, "called with the server's own key but not by its agent, refused");
    Failure::new(
        ErrorCode::Unauthorized,
        format!(
            "this call carries {server}'s key {how}: the key opens nothing without the key pair its agent made when it \
             was installed. If this is the server's own agent and it lost its data folder, install the server again, \
             or replace it. {}",
            either_way(server)
        ),
    )
    .into_response()
}

/// An install key on a call that is not signed: it works only for the agent whose key pair it binds.
fn unsigned_install(server: &ServerId, team: &TeamId) -> Response {
    tracing::warn!(
        %server,
        %team,
        "called with an install key unsigned, refused: its agent is older than the control plane"
    );
    Failure::new(
        ErrorCode::Unauthorized,
        format!(
            "an install key works only on a call signed with the key pair the agent makes (decision 0181): this agent \
             signs nothing, so it is older than the control plane. Install the server again with this control plane's \
             release, or replace it. {}",
            either_way(server)
        ),
    )
    .into_response()
}

/// An install key whose install bound another agent's key pair first.
fn taken(server: &ServerId) -> Response {
    Failure::new(
        ErrorCode::Unauthorized,
        format!(
            "this install key for {server} was first used by an agent with another key pair: someone else may hold a \
             copy of the install. Install the server again, or replace it. {}",
            either_way(server)
        ),
    )
    .into_response()
}

/// An install key that has done its work: someone holds the server's install files, or the server lost its own key.
fn spent(server: &ServerId) -> Response {
    Failure::new(
        ErrorCode::Unauthorized,
        format!(
            "this install key for {server} has been used: the server has its own key now. If the server lost it, \
             install it again, or replace it. {}",
            either_way(server)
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

#[cfg(test)]
#[path = "agent_caller_keys_tests.rs"]
mod keys_tests;
