//! The page where a person lets an MCP client in (decision 0161). The client opens `/oauth/authorize` in their
//! browser; once signed in, they see which program asks and where on their machine it listens, and allowing it is a
//! POST from this page (the session cookie is `SameSite=Lax`, and its `Origin` must be this control plane's), after
//! which their browser takes a one-minute code back to that program. A client or redirect that does not check out is
//! refused on this page, and nothing is sent anywhere.

use axum::extract::{RawQuery, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{Html, IntoResponse, Response};
use weft_application::AccountError;
use weft_domain::oauth::{self, Authorization, AuthorizationAsk, AuthorizeRefused, IssuedCode};
use weft_domain::{PERSONAL_TOKEN_DAYS, SignedIn};

use super::auth::from_here;
use super::cli_login::session;
use super::oauth::{AUTHORIZE_PATH, resource, sealed};
use super::page_policy;
use super::pages::{escape, form_field, page, query_value};
use crate::state::{AppState, Stores};

/// The fields an authorization is asked with, each named as OAuth names it, in the order the form repeats them.
const FIELDS: [&str; 7] = [
    "response_type",
    "client_id",
    "redirect_uri",
    "code_challenge",
    "code_challenge_method",
    "state",
    "resource",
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
    };
    let allowed = super::oauth::resources(state);
    let allowed_refs: Vec<&str> = allowed.iter().map(String::as_str).collect();
    oauth::authorize(&ask, &allowed_refs).map_err(|refused| match refused {
        AuthorizeRefused::Shown(why) => {
            let body = format!("<p>{}</p><p>Nothing was sent to the program.</p>", escape(&why.to_string()));
            (StatusCode::BAD_REQUEST, Html(page("This sign-in cannot go on", &body))).into_response()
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
    let Some(signed_in) = session(&state, &headers).await else {
        // Only what was checked rides through GitHub, in a cookie a browser keeps up to 4096 bytes: whatever else
        // the client put in its query stays behind.
        let again: Vec<String> = fields(&state, &authorization)
            .iter()
            .map(|(name, value)| format!("{name}={}", query_value(value)))
            .collect();
        let next = format!("{AUTHORIZE_PATH}?{}", again.join("&"));
        return see_other(&format!("/v1/auth/github?next={}", query_value(&next)));
    };
    consent(&state, &authorization, &signed_in)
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
    ]
    .into_iter()
    .filter(|(_, value)| !value.is_empty())
    .collect()
}

/// The page that asks: the client's name as it gave it, where it listens, who it will act as, and the form that
/// repeats the authorization for the POST. Its policy lets that form send the browser on to the client alone.
fn consent<S: Stores>(state: &AppState<S>, authorization: &Authorization, signed_in: &SignedIn) -> Response {
    let hidden: String = fields(state, authorization)
        .iter()
        .map(|(name, value)| format!("<input type=\"hidden\" name=\"{name}\" value=\"{}\">", escape(value)))
        .collect();
    let body = format!(
        "<p>A program on your computer, calling itself <strong>{name}</strong>, asks to act as \
         <strong>{login}</strong> on this Weft control plane: everything you can do here, with a token of its own \
         that works for {PERSONAL_TOKEN_DAYS} days while you are a member of this team.</p>\
         <p>Your browser will hand it over at <code>{listener}</code>. Allow it only if you have just started \
         signing it in.</p><form method=\"post\" action=\"{AUTHORIZE_PATH}\">{hidden}\
         <button type=\"submit\" name=\"decision\" value=\"allow\">Allow</button> \
         <button type=\"submit\" name=\"decision\" value=\"deny\">Deny</button></form>",
        name = escape(&authorization.client.name),
        login = escape(signed_in.user.login.as_str()),
        listener = escape(&authorization.redirect.listener()),
    );
    let html = page("Let a program in", &body);
    let policy = page_policy::sending_forms_to(&html, &state.domains, &authorization.redirect.origin());
    ([(header::CONTENT_SECURITY_POLICY, policy)], Html(html)).into_response()
}

/// `POST /oauth/authorize`: the person's answer, from this control plane's own page. Allowed, the browser takes a
/// code for the member and the team they act for back to the client; denied, or not a member, OAuth's
/// `access_denied`.
pub(super) async fn answer<S: Stores>(
    State(state): State<AppState<S>>,
    headers: HeaderMap,
    body: String,
) -> Response {
    if !from_here(&headers, &state.public_url) {
        let why = "<p>A program is let in from this control plane's own page, and nowhere else.</p>";
        return (StatusCode::FORBIDDEN, Html(page("Not from this control plane", why))).into_response();
    }
    let authorization = match asked(&state, &body) {
        Ok(authorization) => authorization,
        Err(refused) => return refused,
    };
    let Some(signed_in) = session(&state, &headers).await else {
        let why = "<p>Sign the program in again from the start.</p>";
        return (StatusCode::UNAUTHORIZED, Html(page("Not signed in", why))).into_response();
    };
    if form_field(&body, "decision").as_deref() != Some("allow") {
        return see_other(&authorization.error_back("access_denied", "the person did not let it in"));
    }
    let login = signed_in.user.login;
    let team = match state.accounts().team_of(&login, signed_in.user.created_at).await {
        Ok(Some(team)) => team,
        Ok(None) => {
            let why = format!("{login} is not a member of a team on this control plane");
            return see_other(&authorization.error_back("access_denied", &why));
        }
        Err(AccountError::TooNew(too_new)) => {
            return see_other(&authorization.error_back("access_denied", &too_new.to_string()));
        }
        Err(error) => {
            let why = format!("<p>{}</p>", escape(&error.to_string()));
            return (StatusCode::SERVICE_UNAVAILABLE, Html(page("Sign-in failed", &why))).into_response();
        }
    };
    let nonce = state.ids.next("code");
    let code = IssuedCode::new(&authorization, login.as_str(), team.as_str(), state.clock.now(), nonce);
    let mut answer = see_other(&authorization.code_back(&sealed(&state, &code)));
    answer.headers_mut().insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    answer
}
