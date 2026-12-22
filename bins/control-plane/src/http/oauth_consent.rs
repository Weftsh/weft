//! The page where a person lets an MCP client in (decision 0161). The client opens `/oauth/authorize` in their
//! browser; once signed in, they see who asks and where its code goes, and choose what it may do (`oauth_consent_page`,
//! decision 0241). Allowing it is a POST from this page (its `Origin` must be this control plane's:
//! `auth::hold_sessions_to_own_pages`), after which their browser takes a one-minute code back to that client. A client or
//! redirect that does not check out is refused on this page, and nothing is sent anywhere.

use axum::extract::{RawQuery, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use weft_application::AccountError;
use weft_domain::oauth::{self, Allowed, Authorization, AuthorizationAsk, AuthorizeRefused, IssuedCode};
use weft_domain::{Project, READ_SCOPE, SignedIn};

use super::cli_login::session;
use super::codes;
use super::join;
use super::oauth::{AUTHORIZE_PATH, resource};
use super::oauth_consent_page::{Asked, Unsaid, chosen};
use super::pages::{escape, form_field, page, query_value};
use crate::state::{AppState, Stores};

/// The fields an authorization is asked with, each named as OAuth names it, in the order the form repeats them.
const FIELDS: [&str; 8] = [
    "response_type",
    "client_id",
    "redirect_uri",
    "code_challenge",
    "code_challenge_method",
    "state",
    "resource",
    "scope",
];

/// What `fields` (a query, or the form that repeats it) asks for, checked.
fn asked<S: Stores>(state: &AppState<S>, fields: &str) -> Result<Authorization, Response> {
    let values: Vec<Option<String>> = FIELDS.iter().map(|name| form_field(fields, name)).collect();
    let at = |i: usize| values.get(i).and_then(Option::as_deref);
    let ask = AuthorizationAsk {
        response_type: at(0),
        client_id: at(1),
        redirect_uri: at(2),
        code_challenge: at(3),
        code_challenge_method: at(4),
        state: at(5),
        resource: at(6),
        scope: at(7),
    };
    let allowed = super::oauth::resources(state);
    let allowed_refs: Vec<&str> = allowed.iter().map(String::as_str).collect();
    oauth::authorize(&ask, &allowed_refs).map_err(|refused| match refused {
        AuthorizeRefused::Shown(why) => {
            let body = format!("<p>{}</p><p>Nothing was sent to the program.</p>", escape(&why.to_string()));
            (StatusCode::BAD_REQUEST, page("This sign-in cannot go on", &body)).into_response()
        }
        AuthorizeRefused::Sent { to } => see_other(&to),
    })
}

fn see_other(to: &str) -> Response {
    (StatusCode::SEE_OTHER, [(header::LOCATION, to)]).into_response()
}

/// `GET /oauth/authorize?…`: sign in first if needed, then ask the person whether to let the client in.
pub(super) async fn ask<S: Stores>(
    State(state): State<AppState<S>>,
    headers: HeaderMap,
    RawQuery(query): RawQuery,
) -> Response {
    let query = query.unwrap_or_default();
    let authorization = match asked(&state, &query) {
        Ok(authorization) => authorization,
        Err(refused) => return refused,
    };
    // Only what was checked rides through GitHub, in a cookie a browser keeps up to 4096 bytes: whatever else the client
    // put in its query stays behind.
    let again: Vec<String> = fields(&state, &authorization)
        .iter()
        .map(|(name, value)| format!("{name}={}", query_value(value)))
        .collect();
    let here = format!("{AUTHORIZE_PATH}?{}", again.join("&"));
    let Some(signed_in) = session(&state, &headers).await else {
        return see_other(&format!("/v1/auth/github?next={}", query_value(&here)));
    };
    if let Some(first) = join::asked_first(&state, &signed_in.user, &here).await {
        return first;
    }
    // On no team, there is nothing to choose among: answering the page says so to the client.
    let projects = match state.accounts().team_of(&signed_in.user).await {
        Ok(Some(on)) => state.projects().list(&on.team).await.unwrap_or_default(),
        _ => Vec::new(),
    };
    consent(&state, &authorization, &signed_in, &projects, None)
}

/// The authorization as checked, field by field, as the consent form repeats it and a sign-in comes back to it.
fn fields<S: Stores>(state: &AppState<S>, authorization: &Authorization) -> Vec<(&'static str, String)> {
    [
        ("response_type", "code".to_owned()),
        ("client_id", authorization.client.id()),
        ("redirect_uri", authorization.redirect.as_str().to_owned()),
        ("code_challenge", authorization.challenge.clone()),
        ("code_challenge_method", "S256".to_owned()),
        ("state", authorization.state.clone().unwrap_or_default()),
        ("resource", resource(state)),
        ("scope", if authorization.asks_to_read { READ_SCOPE.to_owned() } else { String::new() }),
    ]
    .into_iter()
    .filter(|(_, value)| !value.is_empty())
    .collect()
}

/// The page that asks, with the form that repeats the authorization for the POST. Its policy lets that form send the
/// browser on to the client alone.
fn consent<S: Stores>(
    state: &AppState<S>,
    authorization: &Authorization,
    signed_in: &SignedIn,
    projects: &[Project],
    unsaid: Option<Unsaid>,
) -> Response {
    let hidden: String = fields(state, authorization)
        .iter()
        .map(|(name, value)| format!("<input type=\"hidden\" name=\"{name}\" value=\"{}\">", escape(value)))
        .collect();
    let login = signed_in.user.login.as_str();
    let asked = Asked { authorization, hidden: &hidden, login, projects, unsaid };
    let status = if unsaid.is_some() { StatusCode::UNPROCESSABLE_ENTITY } else { StatusCode::OK };
    let shown = page(&asked.title(), &asked.body()).sending_forms_to(authorization.redirect.origins());
    (status, shown).into_response()
}

/// `POST /oauth/authorize`: the person's answer, from this control plane's own page. Allowed, the browser takes a
/// code for the member and the team they act for back to the client; denied, or not a member, OAuth's
/// `access_denied`.
pub(super) async fn answer<S: Stores>(
    State(state): State<AppState<S>>,
    headers: HeaderMap,
    body: String,
) -> Response {
    let authorization = match asked(&state, &body) {
        Ok(authorization) => authorization,
        Err(refused) => return refused,
    };
    let Some(signed_in) = session(&state, &headers).await else {
        let why = "<p>Sign the program in again from the start.</p>";
        return (StatusCode::UNAUTHORIZED, page("Not signed in", why)).into_response();
    };
    if form_field(&body, "decision").as_deref() != Some("allow") {
        return see_other(&authorization.error_back("access_denied", "the person did not let it in"));
    }
    let user = &signed_in.user;
    let team = match state.accounts().team_of(user).await {
        Ok(Some(on)) => on.team,
        Ok(None) => {
            let why = format!("{} is not a member of a team on this control plane", user.login);
            return see_other(&authorization.error_back("access_denied", &why));
        }
        Err(no_team @ (AccountError::TooNew(_) | AccountError::Invited(_))) => {
            return see_other(&authorization.error_back("access_denied", &no_team.to_string()));
        }
        Err(error) => return failed(&error),
    };
    let projects = match state.projects().list(&team).await {
        Ok(projects) => projects,
        Err(error) => return failed(&error),
    };
    // The page again, for whoever said nothing of what it may do, or ticked no project: never the most it could mean.
    let access = match chosen(&body, &projects) {
        Ok(access) => access,
        Err(unsaid) => return consent(&state, &authorization, &signed_in, &projects, Some(unsaid)),
    };
    let nonce = state.ids.next("code");
    let by = Allowed { person: &user.account(), team: team.as_str(), access: &access };
    let code = IssuedCode::new(&authorization, by, state.clock.now(), nonce);
    let mut answer = see_other(&authorization.code_back(&codes::MCP.seal(&state, &code)));
    answer.headers_mut().insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    answer
}

fn failed(error: &impl std::fmt::Display) -> Response {
    let why = format!("<p>{}</p>", escape(&error.to_string()));
    (StatusCode::SERVICE_UNAVAILABLE, page("Sign-in failed", &why)).into_response()
}
