//! The way into the demo from a browser (decision 2439): a link that signs nobody in, and out of nothing.

use axum::Router;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use weft_domain::SESSION_LENGTH;

use super::cookies::{self, SESSION};
use super::pages::page;
use super::sign_in::redirect;
use crate::demo;
use crate::errors::because;
use crate::state::{AppState, Stores};

pub(super) fn routes<S: Stores>() -> Router<AppState<S>> {
    Router::new().route("/v1/auth/demo", get(enter::<S>))
}

/// `GET /v1/auth/demo`: gives the browser the demo's session and its mark, and goes to the dashboard. Any site may send
/// a browser here, so one that is signed in keeps its session, and so does one of which that could not be read.
async fn enter<S: Stores>(State(state): State<AppState<S>>, headers: HeaderMap) -> Response {
    if !state.demo {
        let body = "<p>This control plane has no demo to look around.</p><p><a href=\"/\">Go to the dashboard</a></p>";
        return (StatusCode::NOT_FOUND, page("There is no demo here", body)).into_response();
    }
    match super::cli_login::session(&state, &headers).await {
        Ok(Some(_)) => redirect("/", &[]),
        Ok(None) => {
            let (session, length) = (demo::session(state.tokens.as_ref()), SESSION_LENGTH.as_secs());
            let set = [
                cookies::set(SESSION, &session, length, &state.public_url),
                cookies::set_mark(state.tokens.as_ref(), &session, length, &state.public_url),
            ];
            redirect("/", &set)
        }
        Err(error) => {
            let body = "<p>Weft could not read whether you are signed in, so it changed nothing. Try again in a \
                        moment.</p><p><a href=\"/v1/auth/demo\">Try again</a></p><p><a href=\"/\">Back to sign in</a></p>";
            let told = (StatusCode::SERVICE_UNAVAILABLE, page("The demo did not open", body)).into_response();
            because(&error, told)
        }
    }
}

#[cfg(test)]
#[path = "demo_entry_tests.rs"]
mod tests;
