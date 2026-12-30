//! Who is asking: a bearer token (the operator's, a member's personal token, an agent token, or an app's own key),
//! or a browser's sign-in session (decision 0042). The caller and the team it acts for go with the request.

use axum::extract::{Request, State};
use axum::http::{HeaderMap, HeaderValue, Method, StatusCode, header};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use weft_application::{AccountError, AppKeys, Holder, SessionCaller};
use weft_contracts::demo::OFFERED_HEADER;
use weft_contracts::{ErrorCode, TEAM_HEADER};
use weft_domain::{Caller, TeamId};

use super::cookies::{self, SESSION};
use super::oauth::MCP_PATH;
use super::pages::{escape, page};
use super::{Failure, Team, same};
use crate::demo;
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
                let found = by_session(&state, session).await;
                request.extensions_mut().insert(BySession);
                found
            }
            None => Err(unauthorized()),
        },
    };
    let (team, caller) = match found {
        Ok(found) => found,
        Err(refused) => return with_no_mark_left(&request, refused, &state),
    };
    // The demo's caller goes no further in than this: what it is answered is a sample, or a refusal (decision 2431).
    if caller == Caller::Demo {
        return demo::answer(&state, &request).map_or_else(unauthorized, |answer| naming(&team, answer));
    }
    let to_a_session = request.extensions().get::<BySession>().is_some();
    let named = |answer| if to_a_session { naming(&team, answer) } else { answer };
    if let Some(refused) = super::api_limits::hold_caller(&state, &team, &caller) {
        return named(refused);
    }
    request.extensions_mut().insert(caller);
    request.extensions_mut().insert(Team(team.clone()));
    let writes = !matches!(*request.method(), Method::GET | Method::HEAD);
    let response = next.run(request).await;
    // A change is made known once it is in the store, never before (decision 0043, `specs/tla/HeldClaim.tla`).
    if writes && response.status().is_success() {
        state.changes.announce_aside(&team);
    }
    named(response)
}

/// `answer`, saying that it was made for `team`: a browser's session acts for another once its member was moved, and a
/// page must not take an answer that was on its way for the other's (decision 0259, `Answer` in
/// `specs/tla/KeptAnswers.tla`).
fn naming(team: &TeamId, mut answer: Response) -> Response {
    // An id is small letters, digits, `_` and `-`, so it is always a header's value.
    if let Ok(team) = HeaderValue::from_str(team.as_str()) {
        answer.headers_mut().insert(TEAM_HEADER, team);
    }
    answer
}

/// `auth.whoami`'s path.
const WHO_AM_I: &str = "/v1/me";

/// Clears the mark of the browser's sign-in where `refused` tells it that its session is over (decision 0259). A read
/// alone does: a form on another site may send anything else to that path, and comes without the session's cookie. Where
/// there is a demo it says so too, for the sign-in page.
fn with_no_mark_left<S: Stores>(request: &Request, mut refused: Response, state: &AppState<S>) -> Response {
    let asked = request.method() == Method::GET && request.uri().path() == WHO_AM_I;
    if asked
        && bearer(request.headers()).is_none()
        && refused.status() == StatusCode::UNAUTHORIZED
        && let Ok(cleared) = cookies::clear_mark(&state.public_url).parse()
    {
        refused.headers_mut().append(header::SET_COOKIE, cleared);
        if state.demo {
            refused.headers_mut().insert(OFFERED_HEADER, HeaderValue::from_static("1"));
        }
    }
    refused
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

/// What reads no session, whatever cookie comes with it, so nothing is done in anyone's name. The page a mailed link
/// opens tells no site its address, and so its form says no `Origin` either (`Referrer-Policy: no-referrer`). MCP takes
/// a bearer token alone, and answers anything else with where a client signs in.
const READS_NO_SESSION: [&str; 2] = ["/alerts/confirm", MCP_PATH];

/// Refuses every change a browser's session is behind that did not come from this control plane's own pages, as
/// `Origin` says, so another site cannot make a signed-in browser act. The cookie's `SameSite=Lax` holds off most of
/// them and not all: an app on a host of the control plane's own site is no other site to a browser. It goes round
/// every route there is, so none, now or later, takes the cookie's word without it. A bearer token wins over a cookie
/// (`require_token`), and no other site can have a browser send one.
pub(super) async fn hold_sessions_to_own_pages<S: Stores>(
    State(state): State<AppState<S>>,
    request: Request,
    next: Next,
) -> Response {
    let headers = request.headers();
    let by_cookie = !request.method().is_safe()
        && bearer(headers).is_none()
        && cookies::read(headers, SESSION, &state.public_url).is_some()
        && !READS_NO_SESSION.contains(&request.uri().path());
    if !by_cookie || from_here(headers, &state.public_url) {
        return next.run(request).await;
    }
    let why = "a change made with a browser's session must come from this control plane's own pages";
    let accepts = headers.get(header::ACCEPT).and_then(|value| value.to_str().ok()).unwrap_or_default();
    if !accepts.contains("text/html") {
        return Failure::new(ErrorCode::Forbidden, why).into_response();
    }
    let body = format!("<p>Nothing was done: {why}, at {}.</p>", escape(&state.public_url));
    (StatusCode::FORBIDDEN, page("Not from this control plane", &body)).into_response()
}

/// A browser's session: a member, for their first team, or the demo's, where there is one.
async fn by_session<S: Stores>(state: &AppState<S>, session: &str) -> Result<(TeamId, Caller), Response> {
    if state.demo && demo::is_the_demos(session) {
        return Ok((TeamId::demo(), Caller::Demo));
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
        Ok(SessionCaller::Invited(asked)) => Err(Failure::from(AccountError::Invited(asked)).into_response()),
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

    #[test]
    fn compares_tokens_without_short_circuiting_on_length_alone() {
        assert!(same(b"abc", b"abc"));
        assert!(!same(b"abc", b"abd"));
        assert!(!same(b"abc", b"abcd"));
    }
}
