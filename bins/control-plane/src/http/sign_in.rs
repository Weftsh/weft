//! Signing in with GitHub, as browser pages (decision 0013): start, GitHub's callback, the page that hands
//! the CLI a token, and the page that says who is signed in. They are pages, not API operations: a person
//! uses them, in a browser.

use axum::extract::{Query, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{Html, IntoResponse, Response};
use serde::Deserialize;
use weft_domain::SESSION_LENGTH;
use weft_ports::GitHubError;

use super::cookies::{self, OAUTH, SESSION};
use super::pages::{escape, page};
use crate::state::{AppState, Stores};

/// Where a sign-in lands when it was not asked to go anywhere (or was asked to leave this control plane).
pub(super) const SIGNED_IN: &str = "/v1/auth/signed-in";
const CALLBACK: &str = "/v1/auth/github/callback";
/// How long GitHub may keep the browser before the sign-in has to start again.
const OAUTH_SECONDS: u64 = 600;

#[derive(Deserialize)]
pub(super) struct Start {
    next: Option<String>,
}

/// Only a path on this control plane: never another host, whatever `next` says.
fn local(next: Option<&str>) -> String {
    match next {
        Some(path) if path.starts_with('/') && !path.starts_with("//") && !path.contains('\\') => {
            path.to_owned()
        }
        _ => SIGNED_IN.to_owned(),
    }
}

fn hex(text: &str) -> String {
    text.bytes().map(|b| format!("{b:02x}")).collect()
}

fn unhex(text: &str) -> Option<String> {
    let bytes = (0..text.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(text.get(i..i + 2)?, 16).ok())
        .collect::<Option<Vec<u8>>>()?;
    String::from_utf8(bytes).ok()
}

fn redirect(to: &str, cookies: &[String]) -> Response {
    let mut response = (StatusCode::SEE_OTHER, [(header::LOCATION, to.to_owned())]).into_response();
    for cookie in cookies {
        if let Ok(value) = cookie.parse() {
            response.headers_mut().append(header::SET_COOKIE, value);
        }
    }
    response
}

fn refused(status: StatusCode, title: &str, message: &str) -> Response {
    (status, Html(page(title, &format!("<p>{}</p>", escape(message))))).into_response()
}

fn not_set_up() -> Response {
    refused(
        StatusCode::NOT_FOUND,
        "Sign-in is off",
        "GitHub sign-in is not set up on this control plane: its operator sets WEFT_GITHUB_CLIENT_ID and \
         WEFT_GITHUB_CLIENT_SECRET.",
    )
}

/// `GET /v1/auth/github?next=`: off to GitHub, with a `state` the browser also keeps in a cookie.
pub(super) async fn start<S: Stores>(
    State(state): State<AppState<S>>,
    Query(start): Query<Start>,
) -> Response {
    let Some(github) = &state.github else { return not_set_up() };
    let nonce = state.tokens.issue();
    let next = local(start.next.as_deref());
    let cookie =
        cookies::set(OAUTH, &format!("{nonce}.{}", hex(&next)), "/v1/auth", OAUTH_SECONDS, &state.public_url);
    let url = github.authorize_url(&nonce, &format!("{}{CALLBACK}", state.public_url));
    redirect(&url, &[cookie])
}

#[derive(Deserialize)]
pub(super) struct Callback {
    code: Option<String>,
    state: Option<String>,
}

/// `GET /v1/auth/github/callback`: GitHub sends the browser back with a code; the `state` must be the one
/// this browser started with.
pub(super) async fn callback<S: Stores>(
    State(state): State<AppState<S>>,
    headers: HeaderMap,
    Query(back): Query<Callback>,
) -> Response {
    let Some(github) = &state.github else { return not_set_up() };
    let started = cookies::read(&headers, OAUTH).and_then(|value| value.split_once('.'));
    let next = match (started, back.state.as_deref()) {
        (Some((nonce, next)), Some(returned)) if super::same(nonce.as_bytes(), returned.as_bytes()) => {
            local(unhex(next).as_deref())
        }
        _ => {
            return refused(
                StatusCode::BAD_REQUEST,
                "Sign-in not finished",
                "This sign-in was started in another browser, or took too long: start signing in again.",
            );
        }
    };
    let code = back.code.unwrap_or_default();
    let user = match github.identify(&code, &format!("{}{CALLBACK}", state.public_url)).await {
        Ok(user) => user,
        Err(GitHubError::Refused(why)) => {
            return refused(
                StatusCode::BAD_REQUEST,
                "Sign-in refused",
                &format!("GitHub said {why}: start signing in again."),
            );
        }
        Err(error @ GitHubError::Unavailable(_)) => {
            return refused(StatusCode::SERVICE_UNAVAILABLE, "GitHub is unreachable", &error.to_string());
        }
    };
    let token = match state.accounts().sign_in(user).await {
        Ok(token) => token,
        Err(error) => return refused(StatusCode::SERVICE_UNAVAILABLE, "Sign-in failed", &error.to_string()),
    };
    let session = cookies::set(SESSION, &token, "/", SESSION_LENGTH.as_secs(), &state.public_url);
    let cleared = cookies::set(OAUTH, "", "/v1/auth", 0, &state.public_url);
    redirect(&next, &[session, cleared])
}

/// `GET /v1/auth/signed-in`: who this browser is signed in as, and whether they are on the team.
pub(super) async fn signed_in<S: Stores>(State(state): State<AppState<S>>, headers: HeaderMap) -> Response {
    let session = match cookies::read(&headers, SESSION) {
        Some(token) => state.accounts().signed_in(token).await.ok().flatten(),
        None => None,
    };
    let Some(session) = session else {
        let body = "<p>You are not signed in.</p><p><a href=\"/v1/auth/github\">Sign in with GitHub</a></p>";
        return Html(page("Not signed in", body)).into_response();
    };
    let login = session.user.login;
    let member = state.accounts().is_member(&state.team, &login).await.unwrap_or(false);
    let status = if member {
        "You are a member of this team: the CLI signs in with <code>weft login</code>.".to_owned()
    } else {
        format!(
            "You are not a member of this team: a member can add you with <code>weft members add {}</code>.",
            escape(login.as_str())
        )
    };
    Html(page(
        "Signed in",
        &format!(
            "<p>Signed in with GitHub as <strong>{}</strong>.</p><p>{status}</p>",
            escape(login.as_str())
        ),
    ))
    .into_response()
}
