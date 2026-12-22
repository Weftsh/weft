//! Who is asking: a bearer token (the operator's, a member's personal token, an agent token, or an app's own key),
//! or a browser's sign-in session (decision 0042). The caller and the team it acts for go with the request.

use axum::extract::{Request, State};
use axum::http::{HeaderMap, Method, header};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use weft_application::{AppKeys, Holder, SessionCaller};
use weft_contracts::ErrorCode;
use weft_domain::{Caller, TeamId};

use super::cookies::{self, SESSION};
use super::{Failure, Team, same};
use crate::state::{AppState, Stores};

/// Marks a request a browser's session asks, in its extensions: a secret no session is given is refused it further in
/// (`weft_contracts::secrets`).
#[derive(Debug, Clone, Copy)]
pub(crate) struct BySession;

/// The operator's token, the personal token of someone still on its team, an agent token that has not run
/// out (held to its scope further in), or the session of a browser signed in as a member. A bearer token wins
/// over a cookie.
pub(super) async fn require_token<S: Stores>(
    State(state): State<AppState<S>>,
    mut request: Request,
    next: Next,
) -> Response {
    let found = match bearer(request.headers()) {
        Some(token) => by_token(&state, token).await.map(|held| {
            // The activity log tells the member from the program that acts as them.
            if let Some(through) = held.through {
                request.extensions_mut().insert(through);
            }
            (held.team, held.caller)
        }),
        None => match cookies::read(request.headers(), SESSION, &state.public_url) {
            Some(session) => {
                let found = by_session(&state, request.method(), request.headers(), session).await;
                request.extensions_mut().insert(BySession);
                found
            }
            None => Err(unauthorized()),
        },
    };
    let (team, caller) = match found {
        Ok(found) => found,
        Err(refused) => return refused,
    };
    if let Some(refused) = super::api_limits::hold_caller(&state, &team, &caller) {
        return refused;
    }
    request.extensions_mut().insert(caller);
    request.extensions_mut().insert(Team(team.clone()));
    let writes = !matches!(*request.method(), Method::GET | Method::HEAD);
    let response = next.run(request).await;
    // A change is made known once it is in the store, never before (decision 0043, `specs/tla/HeldClaim.tla`).
    if writes && response.status().is_success() {
        state.changes.announce(Some(&team)).await;
    }
    response
}

pub(super) async fn by_token<S: Stores>(state: &AppState<S>, token: &str) -> Result<Holder, Response> {
    let itself = |team, caller| Holder { team, caller, through: None };
    if same(token.as_bytes(), state.token.as_bytes()) {
        return Ok(itself(TeamId::first(), Caller::Operator));
    }
    // An app's own key is known by its signature, and production's by its generation too (decision 0187); what it
    // may do is held further in.
    if let Some(key) = (AppKeys { auth: state.app_keys.as_ref() }).check(token) {
        super::app_key::taken(state, &key).await?;
        return Ok(itself(key.team.clone(), Caller::App(key)));
    }
    match state.accounts().holder_of(token).await {
        Ok(Some(found)) => Ok(found),
        Ok(None) => Err(unauthorized()),
        Err(error) => Err(Failure::from(error).into_response()),
    }
}

/// A browser's session: a member, for their first team. A change it asks for must come from this control
/// plane's own pages, as `Origin` says, so another site cannot make a signed-in browser act.
async fn by_session<S: Stores>(
    state: &AppState<S>,
    method: &Method,
    headers: &HeaderMap,
    session: &str,
) -> Result<(TeamId, Caller), Response> {
    let reads = matches!(*method, Method::GET | Method::HEAD);
    if !reads && !from_here(headers, &state.public_url) {
        return Err(Failure::new(
            ErrorCode::Forbidden,
            "a change made with a browser's session must come from this control plane's own pages",
        )
        .into_response());
    }
    match state.accounts().session_caller(session).await {
        Ok(SessionCaller::Member(team, caller)) => Ok((team, caller)),
        Ok(SessionCaller::SignedOut) => Err(Failure::new(
            ErrorCode::Unauthorized,
            "this browser is not signed in: sign in with GitHub again",
        )
        .into_response()),
        // Signed in, but not a member: who they are is known, what they may do is nothing (403, not 401).
        Ok(SessionCaller::OnNoTeam(login)) => Err(Failure::new(
            ErrorCode::Forbidden,
            format!(
                "signed in with GitHub as {login}, who is not a member of a team yet: ask a member to add you \
                 with `weft members add {login}`"
            ),
        )
        .into_response()),
        // Too new for a team of their own (decision 0088): told how old their account is, and when it will do.
        Ok(SessionCaller::TooNew(too_new)) => {
            Err(Failure::new(ErrorCode::Forbidden, too_new.to_string()).into_response())
        }
        Err(error) => Err(Failure::from(error).into_response()),
    }
}

/// Whether the request's `Origin` is the control plane's own, as its public URL says.
pub(super) fn from_here(headers: &HeaderMap, public_url: &str) -> bool {
    let Some(origin) = headers.get(header::ORIGIN).and_then(|value| value.to_str().ok()) else {
        return false;
    };
    origin.eq_ignore_ascii_case(origin_of(public_url))
}

/// `https://cp.example.com` from `https://cp.example.com/some/path`.
fn origin_of(url: &str) -> &str {
    let start = url.find("://").map_or(0, |at| at + 3);
    let end = url.get(start..).and_then(|rest| rest.find('/')).map_or(url.len(), |at| start + at);
    url.get(..end).unwrap_or(url)
}

pub(super) fn unauthorized() -> Response {
    Failure::new(
        ErrorCode::Unauthorized,
        "send `Authorization: Bearer <token>` with a valid token: run `weft login`, or use the operator's token",
    )
    .into_response()
}

pub(super) fn bearer(headers: &HeaderMap) -> Option<&str> {
    headers.get(header::AUTHORIZATION)?.to_str().ok()?.strip_prefix("Bearer ")
}

#[cfg(test)]
mod tests {
    use axum::http::HeaderValue;

    use super::*;

    fn with_origin(origin: &'static str) -> HeaderMap {
        let mut headers = HeaderMap::new();
        headers.insert(header::ORIGIN, HeaderValue::from_static(origin));
        headers
    }

    #[test]
    fn takes_only_the_control_planes_own_origin() {
        assert!(from_here(&with_origin("https://cp.example.com"), "https://cp.example.com"));
        assert!(from_here(&with_origin("https://CP.example.com"), "https://cp.example.com/"));
        assert!(from_here(&with_origin("http://127.0.0.1:4700"), "http://127.0.0.1:4700"));
        assert!(!from_here(&with_origin("https://evil.example"), "https://cp.example.com"));
        assert!(!from_here(&with_origin("https://cp.example.com.evil.example"), "https://cp.example.com"));
        assert!(!from_here(&with_origin("http://cp.example.com"), "https://cp.example.com"));
        assert!(!from_here(&with_origin("null"), "https://cp.example.com"));
        assert!(!from_here(&HeaderMap::new(), "https://cp.example.com"));
    }
}
