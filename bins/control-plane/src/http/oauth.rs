//! The control plane as the authorization server for its own MCP endpoint (decision 0161): what it says about
//! itself, a client's registration, and the exchange of a code for a token. A client on the person's own machine
//! registers (nothing is kept: its id carries its name and redirects), the person allows it on the page in
//! `oauth_consent.rs`, and the code their browser takes back is exchanged here, with the client's PKCE verifier, for
//! a personal token, as `weft login` gets.

use axum::extract::State;
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::json;
use weft_application::{AccountError, Begun};
use weft_domain::oauth::{self, ClientRefused, IssuedCode, McpClient, TokenAsk, TokenRefused};
use weft_domain::{GitHubLogin, IdempotencyScope, TeamId, base64url};

use super::pages::form_field;
use crate::state::{AppState, Stores};

/// Where MCP is served, which a token is for.
pub(super) const MCP_PATH: &str = "/v1/mcp";
pub(super) const AUTHORIZE_PATH: &str = "/oauth/authorize";
const TOKEN_PATH: &str = "/oauth/token";
const REGISTER_PATH: &str = "/oauth/register";
/// What a code is sealed to: a code is opened for nothing else, and nothing else opens as one.
pub(super) const CODE_CONTEXT: &str = "mcp-authorization-code";

/// What a client reads and asks of the control plane to sign in, with no credential but what it carries.
pub(super) fn routes<S: Stores>() -> Router<AppState<S>> {
    Router::new()
        .route("/.well-known/oauth-protected-resource", get(protected_resource::<S>))
        .route("/.well-known/oauth-protected-resource/v1/mcp", get(protected_resource::<S>))
        .route("/.well-known/oauth-authorization-server", get(authorization_server::<S>))
        .route(REGISTER_PATH, post(register::<S>))
        .route(TOKEN_PATH, post(token::<S>))
        .route(AUTHORIZE_PATH, get(super::oauth_consent::ask::<S>).post(super::oauth_consent::answer::<S>))
}

/// The control plane's address, as it calls itself: the issuer of its codes.
pub(super) fn issuer<S: Stores>(state: &AppState<S>) -> &str {
    state.public_url.trim_end_matches('/')
}

/// What a token from here is for: the MCP endpoint (RFC 8707).
pub(super) fn resource<S: Stores>(state: &AppState<S>) -> String {
    format!("{}{MCP_PATH}", issuer(state))
}

/// Where a client reads how to sign in to the MCP endpoint (RFC 9728), as a 401 from it says.
pub(super) fn resource_metadata<S: Stores>(state: &AppState<S>) -> String {
    format!("{}/.well-known/oauth-protected-resource{MCP_PATH}", issuer(state))
}

/// `GET /.well-known/oauth-protected-resource[/v1/mcp]`: the MCP endpoint, and who signs a client in to it.
async fn protected_resource<S: Stores>(State(state): State<AppState<S>>) -> Response {
    Json(json!({
        "resource": resource(&state),
        "authorization_servers": [issuer(&state)],
        "bearer_methods_supported": ["header"],
        "resource_name": "Weft",
    }))
    .into_response()
}

/// `GET /.well-known/oauth-authorization-server` (RFC 8414): the code flow with PKCE, for public clients only.
async fn authorization_server<S: Stores>(State(state): State<AppState<S>>) -> Response {
    let at = issuer(&state);
    Json(json!({
        "issuer": at,
        "authorization_endpoint": format!("{at}{AUTHORIZE_PATH}"),
        "token_endpoint": format!("{at}{TOKEN_PATH}"),
        "registration_endpoint": format!("{at}{REGISTER_PATH}"),
        "response_types_supported": ["code"],
        "grant_types_supported": ["authorization_code"],
        "code_challenge_methods_supported": ["S256"],
        "token_endpoint_auth_methods_supported": ["none"],
    }))
    .into_response()
}

/// What a client registers with (RFC 7591); what it asks for beyond a name and its redirects is answered with what
/// this control plane does, as the RFC allows.
#[derive(Deserialize)]
struct Registration {
    client_name: Option<String>,
    #[serde(default)]
    redirect_uris: Vec<String>,
}

/// OAuth's error answer: `error` and why, never cached.
pub(super) fn oauth_error(status: StatusCode, error: &str, description: &str) -> Response {
    let body = Json(json!({ "error": error, "error_description": description }));
    (status, [(header::CACHE_CONTROL, HeaderValue::from_static("no-store"))], body).into_response()
}

/// `POST /oauth/register`: a client's id, which carries its name and the redirects on the person's machine it
/// listed. Nothing is kept, so registering costs nothing and needs no credential.
async fn register<S: Stores>(State(state): State<AppState<S>>, body: String) -> Response {
    let Ok(asked) = serde_json::from_str::<Registration>(&body) else {
        return oauth_error(
            StatusCode::BAD_REQUEST,
            "invalid_client_metadata",
            "send the client's metadata as JSON",
        );
    };
    let redirects: Vec<&str> = asked.redirect_uris.iter().map(String::as_str).collect();
    let client = match McpClient::register(asked.client_name.as_deref(), &redirects) {
        Ok(client) => client,
        Err(refused @ (ClientRefused::NotLoopback | ClientRefused::Redirects)) => {
            return oauth_error(StatusCode::BAD_REQUEST, "invalid_redirect_uri", &refused.to_string());
        }
        Err(refused) => {
            return oauth_error(StatusCode::BAD_REQUEST, "invalid_client_metadata", &refused.to_string());
        }
    };
    let issued_at = state.clock.now().as_millis() / 1000;
    let kept: Vec<&str> = client.redirects.iter().map(|r| r.as_str()).collect();
    let answer = json!({
        "client_id": client.id(),
        "client_id_issued_at": issued_at,
        "client_name": client.name,
        "redirect_uris": kept,
        "grant_types": ["authorization_code"],
        "response_types": ["code"],
        "token_endpoint_auth_method": "none",
    });
    (StatusCode::CREATED, Json(answer)).into_response()
}

/// A code as the browser carries it: what it was issued for, sealed, in base64url.
pub(super) fn sealed<S: Stores>(state: &AppState<S>, code: &IssuedCode) -> String {
    let text = serde_json::to_string(code).unwrap_or_default();
    base64url::encode(&state.sealer.seal(&text, CODE_CONTEXT))
}

/// What a code this control plane sealed was issued for; nothing for anything else.
fn opened<S: Stores>(state: &AppState<S>, code: &str) -> Option<IssuedCode> {
    let text = state.sealer.open(&base64url::decode(code)?, CODE_CONTEXT).ok()?;
    serde_json::from_str(&text).ok()
}

fn refused(refused: &TokenRefused) -> Response {
    oauth_error(StatusCode::BAD_REQUEST, refused.error(), &refused.to_string())
}

/// `POST /oauth/token`: a personal token for the member who allowed the client, for the code they were given, once,
/// within its minute, by the client and redirect it was given to, with the verifier whose challenge it carries.
async fn token<S: Stores>(State(state): State<AppState<S>>, body: String) -> Response {
    let field = |name: &str| form_field(&body, name);
    let (grant_type, code, redirect_uri) = (field("grant_type"), field("code"), field("redirect_uri"));
    let (client_id, code_verifier, resource_asked) =
        (field("client_id"), field("code_verifier"), field("resource"));
    let ask = TokenAsk {
        grant_type: grant_type.as_deref(),
        code: code.as_deref(),
        redirect_uri: redirect_uri.as_deref(),
        client_id: client_id.as_deref(),
        code_verifier: code_verifier.as_deref(),
        resource: resource_asked.as_deref(),
    };
    if let Err(why) = oauth::token_ask(&ask, &resource(&state)) {
        return refused(&why);
    }
    let Some(issued) = opened(&state, code.as_deref().unwrap_or_default()) else {
        return refused(&TokenRefused::InvalidGrant("the code is not one this control plane gave"));
    };
    let challenge = weft_adapter_crypto::pkce_challenge(code_verifier.as_deref().unwrap_or_default());
    if let Err(why) = oauth::exchange(&issued, &ask, &challenge, state.clock.now()) {
        return refused(&why);
    }
    exchange_once(&state, &issued).await
}

/// The token for `issued`, if its code has not been exchanged before: a second exchange, even a replay of the first
/// answer, is refused, so a code seen by anyone else is worth nothing once its client has used it.
async fn exchange_once<S: Stores>(state: &AppState<S>, issued: &IssuedCode) -> Response {
    // A code's nonce is taken as an idempotency key is, once.
    let (used, codes) = (state.idempotency(), IdempotencyScope::used_codes());
    match used.begin(&codes, &issued.nonce, b"exchanged").await {
        Ok(Begun::Run) => {}
        Ok(_) => {
            return refused(&TokenRefused::InvalidGrant("the code was exchanged already: sign in again"));
        }
        Err(_) => {
            return oauth_error(StatusCode::SERVICE_UNAVAILABLE, "server_error", "try again in a moment");
        }
    }
    let (Ok(team), Ok(login)) = (TeamId::parse(&issued.team), GitHubLogin::parse(&issued.login)) else {
        return refused(&TokenRefused::InvalidGrant("the code names no member"));
    };
    let (status, answer) = match state.accounts().issue_token(&team, &login).await {
        Ok(issued_token) => {
            let seconds =
                issued_token.expires_at.as_millis().saturating_sub(state.clock.now().as_millis()) / 1000;
            let body =
                json!({ "access_token": issued_token.token, "token_type": "Bearer", "expires_in": seconds });
            let no_store = [(header::CACHE_CONTROL, HeaderValue::from_static("no-store"))];
            (StatusCode::OK, (StatusCode::OK, no_store, Json(body)).into_response())
        }
        Err(AccountError::NotAMember(login)) => {
            let why = format!("{login} is no longer a member of this team");
            (StatusCode::BAD_REQUEST, oauth_error(StatusCode::BAD_REQUEST, "invalid_grant", &why))
        }
        Err(_) => {
            let failed =
                oauth_error(StatusCode::SERVICE_UNAVAILABLE, "server_error", "try again in a moment");
            (StatusCode::SERVICE_UNAVAILABLE, failed)
        }
    };
    // Only that it was used is kept, never the token; a failure of ours gives the code back for a retry.
    if let Err(error) = used.finish(&codes, &issued.nonce, status.as_u16(), "exchanged").await {
        eprintln!("oauth: a code's use could not be kept: {error}");
    }
    answer
}

#[cfg(test)]
#[path = "oauth_tests.rs"]
pub(super) mod tests;
