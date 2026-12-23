//! What a browser's session is not enough for: GitHub names the person first, for that one request (decision 0013,
//! `specs/tla/AskedAtGitHub.tla`). `send` seals what was asked, the browser keeps it while it is at GitHub, `back`
//! does it once GitHub named whoever asked, and `confirmed` sends the browser on with the answer.

use axum::Router;
use axum::extract::{Query, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use serde::{Deserialize, Serialize};
use weft_adapter_crypto::pkce_challenge;
use weft_contracts::MemberAdded;
use weft_domain::asked_at_github::{ASKED_SECONDS, AskedAtGitHub, AskedFor, AskedRefused};
use weft_domain::{GitHubAccount, TeamId, Timestamp};
use weft_ports::{GitHubError, SentFor};

use super::pages::{escape, going_on, page, query_value};
use super::sign_in::{CALLBACK, not_set_up};
use super::{add_member, cli_login, codes, cookies, oauth_consent};
use crate::errors::because;
use crate::state::{AppState, Stores};

/// Where the page that answers the button goes on to, and this goes on to GitHub. GitHub's address is never in a page: a
/// script on one of ours could open it without the account picker, and GitHub sends whoever it knows straight back.
const CONFIRM: &str = "/v1/auth/github/confirm";
/// Where the page after GitHub goes on to, and this goes on with the answer. No page holds that: a script on one of ours
/// reads any other by the window it opened it in, and nobody reads a redirect.
const CONFIRMED: &str = "/v1/auth/github/confirmed";
/// How long the browser keeps the answer, which it takes on at once.
const ANSWER_SECONDS: u64 = 60;
/// What a `state` GitHub brings back starts with when it is one of these, and never a sign-in's.
const OURS: &str = "asked.";
/// What the nonce of a request to add a member starts with. A browser lets go of what it kept after ten minutes, and the
/// nonce, in the address it comes back with, still says where to lead it.
const MEMBER: &str = "member";

pub(super) fn routes<S: Stores>() -> Router<AppState<S>> {
    Router::new().route(CONFIRM, get(confirm::<S>)).route(CONFIRMED, get(confirmed::<S>))
}

/// Each request has a cookie of its own, so one asked in another tab, or a sign-in, does not take its place.
fn cookie_of(nonce: &str) -> String {
    format!("weft_asked_{nonce}")
}

/// Sends `account`, signed in here, to GitHub to confirm `what`, for `team`. Nothing is granted yet.
pub(super) fn send<S: Stores>(
    state: &AppState<S>,
    what: AskedFor,
    account: &GitHubAccount,
    team: &TeamId,
) -> Response {
    let nonce = state.ids.next(match &what {
        AskedFor::Member(_) => MEMBER,
        AskedFor::Cli(_) | AskedFor::Client(_) => "asked",
    });
    let to = format!("{CONFIRM}?request={}", query_value(&nonce));
    let cookie = cookie_of(&nonce);
    let asked = AskedAtGitHub::new(what, (account, team), state.clock.now(), state.tokens.issue(), nonce);
    let sealed = codes::ASKED.seal(state, &asked);
    let kept = cookies::set(&cookie, &sealed, ASKED_SECONDS, &state.public_url);
    // The form's own page holds its redirects to `form-action`, GitHub's too: so a page, which goes on by itself.
    ([(header::SET_COOKIE, kept)], going_on("Confirm at GitHub", &to, 0)).into_response()
}

/// The request `nonce` names, as this browser keeps it.
fn kept<S: Stores>(state: &AppState<S>, headers: &HeaderMap, nonce: &str) -> Option<AskedAtGitHub> {
    let sealed = cookies::read(headers, &cookie_of(nonce), &state.public_url)?;
    codes::ASKED.open(state, sealed).filter(|asked: &AskedAtGitHub| asked.nonce == nonce)
}

#[derive(Deserialize)]
struct Confirm {
    #[serde(default)]
    request: String,
}

/// `GET /v1/auth/github/confirm?request=`: off to GitHub, which has the person choose their account.
async fn confirm<S: Stores>(
    State(state): State<AppState<S>>,
    headers: HeaderMap,
    Query(Confirm { request }): Query<Confirm>,
) -> Response {
    let Some(github) = &state.github else { return not_set_up() };
    let Some(asked) = kept(&state, &headers, &request) else { return not_this_browsers(&request) };
    if let Err(why) = asked.in_time(state.clock.now()) {
        return refused(&asked, &why);
    }
    let challenge = pkce_challenge(&asked.verifier);
    let to = github.authorize_url(
        &format!("{OURS}{request}.{challenge}"),
        &format!("{}{CALLBACK}", state.public_url),
        SentFor::Confirming { challenge: &challenge },
    );
    (StatusCode::SEE_OTHER, [(header::LOCATION, to)]).into_response()
}

/// Which request GitHub's `state` is of, when it is one of these and no sign-in's.
pub(super) fn request_of(state: Option<&str>) -> Option<&str> {
    state?.strip_prefix(OURS)
}

/// The browser back from GitHub with `code`, for `request`. Refused, it takes nothing from the request: whoever asked can
/// still come back with GitHub's own answer.
pub(super) async fn back<S: Stores>(
    state: &AppState<S>,
    headers: &HeaderMap,
    request: &str,
    code: &str,
) -> Response {
    let Some(github) = &state.github else { return not_set_up() };
    let (nonce, challenge) = request.split_once('.').unwrap_or_default();
    let Some(asked) = kept(state, headers, nonce)
        .filter(|asked| super::same(pkce_challenge(&asked.verifier).as_bytes(), challenge.as_bytes()))
    else {
        return not_this_browsers(nonce);
    };
    if let Err(why) = asked.in_time(state.clock.now()) {
        return refused(&asked, &why);
    }
    let here = format!("{}{CALLBACK}", state.public_url);
    // With the verifier, so GitHub refuses an answer it gave to another request.
    let account = match github.identify(code, &here, Some(&asked.verifier)).await {
        Ok(user) => user.account(),
        Err(GitHubError::Refused(why)) => {
            let why = format!("GitHub did not confirm it ({why}).");
            return said(StatusCode::BAD_REQUEST, &why, again(&asked.what));
        }
        Err(error @ GitHubError::Unavailable(_)) => return unavailable(&error),
    };
    if let Err(why) = asked.confirmed_by(&account) {
        return refused(&asked, &why);
    }
    if let Err(no) = stands(state, &asked, &account).await {
        return no;
    }
    match codes::ASKED.use_up(state, nonce).await {
        Ok(true) => {}
        Ok(false) => {
            return said(StatusCode::CONFLICT, "This was confirmed and used already.", again(&asked.what));
        }
        Err(error) => return unavailable(&error),
    }
    // Once more, here where it is granted: either may have changed since.
    let (team, now) = match stands(state, &asked, &account).await {
        Ok(stands) => stands,
        Err(no) => return no,
    };
    let granted = match &asked.what {
        AskedFor::Cli(cli) => cli_login::confirmed(state, cli, &account, &team, now).await.map(Answer::At),
        AskedFor::Client(client) => {
            oauth_consent::confirmed(state, client, &account, &team, now).map(Answer::WithCode)
        }
        AskedFor::Member(member) => {
            add_member::confirmed(state, member, &account, &team).await.map(Answer::Added)
        }
    };
    match granted {
        Ok(answer) => on_with(state, &asked, answer),
        Err(no) => ([(header::SET_COOKIE, cleared(state, nonce))], no).into_response(),
    }
}

/// The page that takes the browser on with `answer`, which it keeps in the place of the request: that one is done.
fn on_with<S: Stores>(state: &AppState<S>, asked: &AskedAtGitHub, answer: Answer) -> Response {
    let title = match &asked.what {
        AskedFor::Cli(_) => "Back to the command line",
        AskedFor::Client(_) => "Back to the program",
        AskedFor::Member(_) => "Back to Weft",
    };
    let nonce = &asked.nonce;
    let sealed = codes::ANSWERED.seal(state, &Answered { request: nonce.clone(), to: answer });
    let kept = cookies::set(&cookie_of(nonce), &sealed, ANSWER_SECONDS, &state.public_url);
    let on = format!("{CONFIRMED}?request={}", query_value(nonce));
    // GitHub's own page holds its form's redirects to its `form-action`: so a page here too.
    ([(header::SET_COOKIE, kept)], going_on(title, &on, 0)).into_response()
}

fn cleared<S: Stores>(state: &AppState<S>, nonce: &str) -> String {
    cookies::set(&cookie_of(nonce), "", 0, &state.public_url)
}

/// Where the browser takes the answer to `request`.
#[derive(Serialize, Deserialize)]
struct Answered {
    request: String,
    to: Answer,
}

#[derive(Serialize, Deserialize)]
#[serde(untagged)]
enum Answer {
    /// This very address.
    At(String),
    /// An MCP client's, with its code, which is sealed only as it leaves: the largest, sealed in here too, would not fit
    /// the 4096 bytes of a cookie.
    WithCode(oauth_consent::Handed),
    /// A page of ours, which says whom it added.
    Added(MemberAdded),
}

/// `GET /v1/auth/github/confirmed?request=`: on with the answer this browser keeps, once; or the page that says it, for as
/// long as it is kept, so that loading it again says the same.
async fn confirmed<S: Stores>(
    State(state): State<AppState<S>>,
    headers: HeaderMap,
    Query(Confirm { request }): Query<Confirm>,
) -> Response {
    let answered: Option<Answered> = cookies::read(&headers, &cookie_of(&request), &state.public_url)
        .and_then(|sealed| codes::ANSWERED.open(&state, sealed));
    let Some(answered) = answered.filter(|answered| answered.request == request) else {
        return not_this_browsers(&request);
    };
    let to = match answered.to {
        Answer::At(to) => Some(to),
        Answer::WithCode(handed) => handed.to(&state),
        Answer::Added(added) => return add_member::done(&added),
    };
    let Some(to) = to else { return not_this_browsers(&request) };
    let goes = [
        (header::LOCATION, to),
        (header::SET_COOKIE, cleared(&state, &request)),
        (header::CACHE_CONTROL, "no-store".to_owned()),
    ];
    (StatusCode::SEE_OTHER, goes).into_response()
}

/// Whether there is still time, and `account` is still on the team they asked for: that team, and the moment.
async fn stands<S: Stores>(
    state: &AppState<S>,
    asked: &AskedAtGitHub,
    account: &GitHubAccount,
) -> Result<(TeamId, Timestamp), Response> {
    let now = state.clock.now();
    asked.in_time(now).map_err(|why| refused(asked, &why))?;
    let team = TeamId::parse(&asked.team).map_err(|_| not_this_browsers(&asked.nonce))?;
    match state.accounts().is_member(&team, account).await {
        Ok(true) => Ok((team, now)),
        Ok(false) => {
            if let AskedFor::Client(client) = &asked.what
                && let Some(told) = oauth_consent::no_longer_a_member(state, client, account)
            {
                return Err(on_with(state, asked, Answer::At(told)));
            }
            let why = format!("{} is no longer on the team this was asked for.", account.login());
            let then = format!("Ask a member of the team to add you. {}", again(&asked.what));
            Err(said(StatusCode::FORBIDDEN, &why, &then))
        }
        Err(error) => Err(unavailable(&error)),
    }
}

/// How to ask for it again, in HTML.
const fn again(what: &AskedFor) -> &'static str {
    match what {
        AskedFor::Cli(_) => "Run <code>weft login</code> again.",
        AskedFor::Client(_) => "Start again from the program.",
        AskedFor::Member(_) => add_member::AGAIN,
    }
}

fn refused(asked: &AskedAtGitHub, why: &AskedRefused) -> Response {
    let again = again(&asked.what);
    match why {
        AskedRefused::RanOut => said(StatusCode::GONE, "This took longer than ten minutes.", again),
        AskedRefused::SomebodyElse { asked, named } => {
            let then = format!(
                "Choose {} at GitHub, or sign out of Weft in this browser to go on as {}. {again}",
                escape(asked),
                escape(named)
            );
            said(StatusCode::FORBIDDEN, &format!("{why}."), &then)
        }
    }
}

fn not_this_browsers(request: &str) -> Response {
    let why = "This was finished already, took longer than ten minutes, or was started in another browser.";
    let then =
        if request.starts_with(MEMBER) { add_member::AGAIN } else { "Start again from where you began." };
    said(StatusCode::BAD_REQUEST, why, then)
}

/// Why nothing was granted, and what to do, which is HTML.
fn said(status: StatusCode, why: &str, then: &str) -> Response {
    let body = format!("<p>{} Nothing was granted.</p><p>{then}</p>", escape(why));
    (status, page("Not confirmed", &body)).into_response()
}

fn unavailable(error: &impl std::fmt::Display) -> Response {
    because(error, said(StatusCode::SERVICE_UNAVAILABLE, &format!("{error}."), "Start again in a moment."))
}

#[cfg(test)]
#[path = "asked_at_github_tests.rs"]
pub(in crate::http) mod tests;
