//! The page that signs the CLI in (`weft login`, decision 0013). The CLI listens on `127.0.0.1` and opens
//! this page with its port, a `state` of its own and the challenge of a verifier it keeps; a signed-in member
//! confirms, and the browser takes a one-minute code back to the CLI, which it exchanges here with the verifier for
//! a personal token. Confirming is a POST from this page and from nowhere else
//! (`auth::hold_sessions_to_own_pages`): another site cannot mint a token.

use axum::Json;
use axum::extract::{Query, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{Html, IntoResponse, Response};
use serde::Deserialize;
use weft_application::{AccountError, Issued};
use weft_contracts::{CliCodeUse, CliSignedIn, ErrorCode};
use weft_domain::oauth::pkce_value;
use weft_domain::{CliCode, GitHubAccount, GitHubLogin, PERSONAL_TOKEN_DAYS, SignedIn, TeamId};

use super::cookies::{self, SESSION};
use super::failure::Failure;
use super::pages::{escape, form_field, page, query_value};
use super::{codes, join, page_policy, personal_tokens};
use crate::state::{AppState, Stores};

#[derive(Deserialize)]
pub(super) struct Cli {
    port: Option<String>,
    state: Option<String>,
    challenge: Option<String>,
}

/// A sign-in the CLI asked for.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Asked {
    port: u16,
    state: String,
    /// Absent from a CLI before December 2026, which takes the token itself.
    challenge: Option<String>,
}

impl Cli {
    /// What was asked, if it is a port the CLI could listen on, and a state and a challenge it could have made. A
    /// challenge that is not one is refused, never read as none: that would hand the browser the token.
    fn checked(self) -> Option<Asked> {
        let port: u16 = self.port?.parse().ok().filter(|p| *p >= 1024)?;
        let state = self.state.filter(|s| {
            (16..=128).contains(&s.len())
                && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
        })?;
        if self.challenge.as_deref().is_some_and(|c| !pkce_value(c)) {
            return None;
        }
        Some(Asked { port, state, challenge: self.challenge })
    }
}

impl Asked {
    /// Back to the CLI, with what to tell it beside its own state.
    fn back(&self, answer: &str) -> Response {
        let to = format!("http://127.0.0.1:{}/callback?state={}&{answer}", self.port, self.state);
        let no_store = HeaderValue::from_static("no-store");
        let mut response = (StatusCode::SEE_OTHER, [(header::LOCATION, to)]).into_response();
        response.headers_mut().insert(header::CACHE_CONTROL, no_store);
        response
    }

    fn not_a_member(&self, login: &GitHubLogin) -> Response {
        self.back(&format!("login={login}&error=not_a_member"))
    }
}

fn bad_request() -> Response {
    (
        StatusCode::BAD_REQUEST,
        Html(page("Not a CLI sign-in", "<p>Run <code>weft login</code> to sign the CLI in.</p>")),
    )
        .into_response()
}

pub(super) async fn session<S: Stores>(state: &AppState<S>, headers: &HeaderMap) -> Option<SignedIn> {
    let token = cookies::read(headers, SESSION, &state.public_url)?;
    state.accounts().signed_in(token).await.ok().flatten()
}

/// `GET /v1/auth/cli?port=&state=&challenge=`: sign in first if needed, then ask the person to confirm.
pub(super) async fn confirm<S: Stores>(
    State(state): State<AppState<S>>,
    headers: HeaderMap,
    Query(cli): Query<Cli>,
) -> Response {
    let Some(asked) = cli.checked() else {
        return bad_request();
    };
    let Asked { port, state: cli_state, challenge } = &asked;
    let with_challenge = challenge.as_ref().map(|c| format!("&challenge={c}")).unwrap_or_default();
    let here = format!("/v1/auth/cli?port={port}&state={cli_state}{with_challenge}");
    let Some(signed_in) = session(&state, &headers).await else {
        let to = format!("/v1/auth/github?next={}", query_value(&here));
        return (StatusCode::SEE_OTHER, [(header::LOCATION, to)]).into_response();
    };
    if let Some(first) = join::asked_first(&state, &signed_in.user, &here).await {
        return first;
    }
    let login = escape(signed_in.user.login.as_str());
    let challenge = challenge
        .as_ref()
        .map(|c| format!("<input type=\"hidden\" name=\"challenge\" value=\"{c}\">"))
        .unwrap_or_default();
    let body = format!(
        "<p>Sign the <code>weft</code> command line in as <strong>{login}</strong>? It gets a token of its own, \
         which works while you are a member of this team.</p>\
         <form method=\"post\" action=\"/v1/auth/cli\"><input type=\"hidden\" name=\"port\" value=\"{port}\">\
         <input type=\"hidden\" name=\"state\" value=\"{cli_state}\">{challenge}<button type=\"submit\">Sign the CLI in</button></form>"
    );
    let html = page("Sign in the CLI", &body);
    let policy = page_policy::sending_forms_to(&html, &state.domains, &format!("http://127.0.0.1:{port}"));
    ([(header::CONTENT_SECURITY_POLICY, policy)], Html(html)).into_response()
}

/// `POST /v1/auth/cli`: a code for a member, or word that they are not one, back to the CLI.
pub(super) async fn grant<S: Stores>(
    State(state): State<AppState<S>>,
    headers: HeaderMap,
    body: String,
) -> Response {
    let field = |name: &str| form_field(&body, name);
    let cli = Cli { port: field("port"), state: field("state"), challenge: field("challenge") };
    let Some(asked) = cli.checked() else {
        return bad_request();
    };
    let Some(signed_in) = session(&state, &headers).await else {
        return (
            StatusCode::UNAUTHORIZED,
            Html(page("Not signed in", "<p>Run <code>weft login</code> again.</p>")),
        )
            .into_response();
    };
    let account = signed_in.user.account();
    let login = account.login();
    // A person's token acts for the first team they joined (decision 0041), or a team of their own for an account old
    // enough (decision 0088): one too new is told how long to wait, on the CLI, and one a team has asked, to say.
    let team = match state.accounts().team_of(&signed_in.user).await {
        Err(no_team @ (AccountError::TooNew(_) | AccountError::Invited(_))) => {
            let why = query_value(&no_team.to_string());
            return asked.back(&format!("login={login}&error=not_a_member&why={why}"));
        }
        Ok(None) => return asked.not_a_member(login),
        Ok(Some(on)) => on.team,
        Err(error) => return unavailable(&error),
    };
    if let Some(challenge) = &asked.challenge {
        let (now, nonce) = (state.clock.now(), state.ids.next("code"));
        let code = CliCode::new(challenge.clone(), &account, &team, now, nonce);
        return asked.back(&format!("login={login}&code={}", codes::CLI.seal(&state, &code)));
    }
    match personal_tokens::for_the_cli(&state, &team, &account).await {
        Ok(issued) => asked.back(&token_for_an_older_cli(login, &issued)),
        Err(AccountError::NotAMember(_)) => asked.not_a_member(login),
        Err(error) => unavailable(&error),
    }
}

/// What a CLI from before December 2026, which sends no challenge, takes: the token in the address, where the browser's
/// history keeps it. For one release, for people who have yet to update `weft`; then such a CLI is told to.
fn token_for_an_older_cli(login: &GitHubLogin, issued: &Issued) -> String {
    let (token, stops) = (query_value(&issued.token), issued.expires_at.as_millis());
    // ast-grep-ignore: secret-in-an-address (what that CLI reads)
    format!("login={login}&token={token}&expires_at={stops}&days={PERSONAL_TOKEN_DAYS}")
}

fn unavailable(error: &AccountError) -> Response {
    (StatusCode::SERVICE_UNAVAILABLE, Html(page("Sign-in failed", &escape(&error.to_string()))))
        .into_response()
}

/// `POST /v1/auth/cli/token`: a personal token for the member who confirmed, for the code their browser took back to the
/// CLI, once, within its minute, with the verifier whose challenge it carries.
pub(super) async fn exchange<S: Stores>(
    State(state): State<AppState<S>>,
    Json(sent): Json<CliCodeUse>,
) -> Result<Response, Failure> {
    let refused = |why: &str| Failure::new(ErrorCode::Unauthorized, why);
    let opened: Option<CliCode> = codes::CLI.open(&state, &sent.code);
    let not_ours = "the browser's answer is not this control plane's: run `weft login` again";
    let code = opened.ok_or_else(|| refused(not_ours))?;
    let challenge = weft_adapter_crypto::pkce_challenge(&sent.verifier);
    code.exchange(&challenge, state.clock.now()).map_err(|why| refused(&why.to_string()))?;
    let (Ok(team), Ok(login)) = (TeamId::parse(&code.team), GitHubLogin::parse(&code.login)) else {
        return Err(refused(not_ours));
    };
    match codes::CLI.take(&state, &code.nonce).await {
        Ok(true) => {}
        Ok(false) => return Err(refused("the browser's answer was used already: run `weft login` again")),
        Err(error) => return Err(Failure::new(ErrorCode::Unavailable, error.to_string())),
    }
    let account = GitHubAccount::new(code.github_id, login);
    let answer = match personal_tokens::for_the_cli(&state, &team, &account).await {
        Ok(issued) => {
            let (token, expires_at) = (issued.token, issued.expires_at.as_millis());
            let signed_in = CliSignedIn { login: code.login, token, expires_at, days: PERSONAL_TOKEN_DAYS };
            let no_store = [(header::CACHE_CONTROL, HeaderValue::from_static("no-store"))];
            (no_store, Json(signed_in)).into_response()
        }
        Err(error) => Failure::from(error).into_response(),
    };
    codes::CLI.taken(&state, &code.nonce, answer.status()).await;
    Ok(answer)
}

#[cfg(test)]
#[path = "cli_login_tests.rs"]
mod tests;
