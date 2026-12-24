//! The page that signs the CLI in (`weft login`, decision 0013). The CLI listens on `127.0.0.1` and opens
//! this page with its port, a `state` of its own and the challenge of a verifier it keeps; a signed-in member presses
//! the button, GitHub confirms that it is they (`asked_at_github`), and the browser takes a one-minute code back to the
//! CLI, which it exchanges here with the verifier for a personal token. The button is a POST from this page and from
//! nowhere else
//! (`auth::hold_sessions_to_own_pages`): another site cannot mint a token.

use axum::Json;
use axum::extract::{Query, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use serde::Deserialize;
use weft_application::{AccountError, Issued};
use weft_contracts::{CliCodeUse, CliSignedIn, ErrorCode};
use weft_domain::asked_at_github::{AskedFor, CliAsked};
use weft_domain::oauth::pkce_value;
use weft_domain::{CliCode, GitHubAccount, GitHubLogin, PERSONAL_TOKEN_DAYS, SignedIn, TeamId, Timestamp};

use super::cookies::{self, SESSION};
use super::failure::Failure;
use super::pages::{escape, form_field, page, query_value};
use super::{asked_at_github, codes, join, personal_tokens};
use crate::errors::because;
use crate::state::{AppState, Stores};

#[derive(Deserialize)]
pub(super) struct Cli {
    port: Option<String>,
    state: Option<String>,
    challenge: Option<String>,
}

impl Cli {
    /// What was asked, if it is a port the CLI could listen on, and a state and a challenge it could have made. A
    /// challenge that is not one is refused, never read as none: that would hand the browser the token.
    fn checked(self) -> Option<CliAsked> {
        let port: u16 = self.port?.parse().ok().filter(|p| *p >= 1024)?;
        let state = self.state.filter(|s| {
            (16..=128).contains(&s.len())
                && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
        })?;
        if self.challenge.as_deref().is_some_and(|c| !pkce_value(c)) {
            return None;
        }
        Some(CliAsked { port, state, challenge: self.challenge })
    }
}

/// Where `cli` hears its answer: what to tell it, beside its own state.
fn back_to(cli: &CliAsked, answer: &str) -> String {
    format!("http://127.0.0.1:{}/callback?state={}&{answer}", cli.port, cli.state)
}

/// Back to the CLI from the page's own form, with why there is no token for this person.
fn told(cli: &CliAsked, answer: &str) -> Response {
    let no_store = (header::CACHE_CONTROL, "no-store".to_owned());
    (StatusCode::SEE_OTHER, [(header::LOCATION, back_to(cli, answer)), no_store]).into_response()
}

fn not_a_member(login: &GitHubLogin) -> String {
    format!("login={login}&error=not_a_member")
}

fn bad_request() -> Response {
    (
        StatusCode::BAD_REQUEST,
        page("Not a CLI sign-in", "<p>Run <code>weft login</code> to sign the CLI in.</p>"),
    )
        .into_response()
}

/// Who the browser is signed in as, or `None` for nobody: no cookie, or a session that has ended. One that could not be
/// read is neither, and each page answers that it could not look.
pub(super) async fn session<S: Stores>(
    state: &AppState<S>,
    headers: &HeaderMap,
) -> Result<Option<SignedIn>, AccountError> {
    match cookies::read(headers, SESSION, &state.public_url) {
        Some(token) => state.accounts().signed_in(token).await,
        None => Ok(None),
    }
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
    let CliAsked { port, state: cli_state, challenge } = &asked;
    let with_challenge = challenge.as_ref().map(|c| format!("&challenge={c}")).unwrap_or_default();
    let here = format!("/v1/auth/cli?port={port}&state={cli_state}{with_challenge}");
    let signed_in = match session(&state, &headers).await {
        Ok(Some(signed_in)) => signed_in,
        Ok(None) => {
            let to = format!("/v1/auth/github?next={}", query_value(&here));
            return (StatusCode::SEE_OTHER, [(header::LOCATION, to)]).into_response();
        }
        Err(error) => return unavailable(&error),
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
    page("Sign in the CLI", &body).sending_forms_to(vec![format!("http://127.0.0.1:{port}")]).into_response()
}

/// `POST /v1/auth/cli`: a member goes on to GitHub, which confirms that it is they, however lately they signed in. Word
/// that somebody is not a member goes back to the CLI.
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
    let signed_in = match session(&state, &headers).await {
        Ok(Some(signed_in)) => signed_in,
        Ok(None) => {
            let again = "<p>Run <code>weft login</code> again.</p>";
            return (StatusCode::UNAUTHORIZED, page("Not signed in", again)).into_response();
        }
        Err(error) => return unavailable(&error),
    };
    let account = signed_in.user.account();
    let login = account.login();
    // A person's token acts for the first team they joined (decision 0041), or a team of their own for an account old
    // enough (decision 0088): one too new is told how long to wait, on the CLI, and one a team has asked, to say.
    let team = match state.accounts().team_of(&signed_in.user).await {
        Err(no_team @ (AccountError::TooNew(_) | AccountError::Invited(_))) => {
            let why = query_value(&no_team.to_string());
            return told(&asked, &format!("{}&why={why}", not_a_member(login)));
        }
        Ok(None) => return told(&asked, &not_a_member(login)),
        Ok(Some(on)) => on.team,
        Err(error) => return unavailable(&error),
    };
    asked_at_github::send(&state, AskedFor::Cli(asked), &account, &team)
}

/// `account`, whom GitHub named at `now` as who asked: the address by which their browser takes a code for `team` back to
/// `cli`. It is for a redirect alone, never for a page.
pub(super) async fn confirmed<S: Stores>(
    state: &AppState<S>,
    cli: &CliAsked,
    account: &GitHubAccount,
    team: &TeamId,
    now: Timestamp,
) -> Result<String, Response> {
    let login = account.login();
    let answer = if let Some(challenge) = &cli.challenge {
        let code = CliCode::new(challenge.clone(), account, team, now, state.ids.next("code"));
        format!("login={login}&code={}", codes::CLI.seal(state, &code))
    } else {
        match personal_tokens::for_the_cli(state, team, account).await {
            Ok(issued) => token_for_an_older_cli(login, &issued),
            Err(AccountError::NotAMember(_)) => not_a_member(login),
            Err(error) => return Err(unavailable(&error)),
        }
    };
    Ok(back_to(cli, &answer))
}

/// What a CLI from before December 2026, which sends no challenge, takes: the token in the address, where the browser's
/// history keeps it. For one release, for people who have yet to update `weft`; then such a CLI is told to.
fn token_for_an_older_cli(login: &GitHubLogin, issued: &Issued) -> String {
    let (token, stops) = (query_value(&issued.token), issued.expires_at.as_millis());
    // ast-grep-ignore: secret-in-an-address (what that CLI reads)
    format!("login={login}&token={token}&expires_at={stops}&days={PERSONAL_TOKEN_DAYS}")
}

fn unavailable(error: &AccountError) -> Response {
    because(error, (StatusCode::SERVICE_UNAVAILABLE, page("Sign-in failed", &escape(&error.to_string()))))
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

#[cfg(test)]
#[path = "session_unread_tests.rs"]
mod session_unread_tests;
