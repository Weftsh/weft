//! Signing in with GitHub, as browser pages (decision 0013): start, GitHub's callback, the page that hands
//! the CLI a token, and the page that says who is signed in. They are pages, not API operations: a person
//! uses them, in a browser.

use axum::Router;
use axum::extract::{Query, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use serde::Deserialize;
use weft_application::AccountError;
use weft_domain::{GitHubUser, LocalPath, Membership, SESSION_LENGTH};
use weft_ports::{GitHubError, SentFor};

use super::cookies::{self, OAUTH, SESSION};
use super::pages::{escape, page};
use super::{asked_at_github, join};
use crate::errors::because;
use crate::state::{AppState, Stores};

/// The page that says who is signed in, which `weft login` and the features read.
const SIGNED_IN: &str = "/v1/auth/signed-in";
pub(super) const CALLBACK: &str = "/v1/auth/github/callback";
/// How long GitHub may keep the browser before the sign-in has to start again.
const OAUTH_SECONDS: u64 = 600;

/// What a sign-in link carries: where to go after, and the site's attribution (decision 0028), each value
/// cut to a length a cookie can hold.
fn attribution(query: &std::collections::BTreeMap<String, String>) -> String {
    weft_domain::ATTRIBUTION
        .iter()
        .filter_map(|key| query.get(*key).map(|value| (key, value)))
        .map(|(key, value)| format!("{key}={}", packed(&value.chars().take(200).collect::<String>())))
        .collect::<Vec<_>>()
        .join("&")
}

/// The attribution a sign-in started with, from its cookie.
fn attribution_of(kept: &str) -> std::collections::BTreeMap<String, String> {
    kept.split('&')
        .filter_map(|pair| pair.split_once('='))
        .filter(|(key, _)| weft_domain::ATTRIBUTION.contains(key))
        .filter_map(|(key, value)| Some((key.to_owned(), unpacked(value)?)))
        .collect()
}

/// Only a path on this control plane: never another host, whatever `next` says. Without one, or with one that is
/// not, the dashboard, as the dashboard's own sign-in asks (`signInUrl`): the plain "Signed in" page is a dead end for
/// someone who clicked Sign in on weft.sh.
fn local(next: Option<&str>) -> LocalPath {
    next.and_then(LocalPath::parse).unwrap_or_else(LocalPath::root)
}

/// `text` as the sign-in cookie keeps it: base64url, which holds no `.`, `&` or `=` to split on, and grows a third
/// where hex doubled, so the largest MCP client's sign-in still fits the 4096 bytes a browser keeps (decision 0161).
fn packed(text: &str) -> String {
    weft_domain::base64url::encode(text.as_bytes())
}

fn unpacked(text: &str) -> Option<String> {
    String::from_utf8(weft_domain::base64url::decode(text)?).ok()
}

pub(super) fn redirect(to: &str, cookies: &[String]) -> Response {
    let mut response = (StatusCode::SEE_OTHER, [(header::LOCATION, to.to_owned())]).into_response();
    for cookie in cookies {
        if let Ok(value) = cookie.parse() {
            response.headers_mut().append(header::SET_COOKIE, value);
        }
    }
    response
}

pub(super) fn routes<S: Stores>() -> Router<AppState<S>> {
    Router::new()
        .route("/v1/auth/github", get(start::<S>))
        .route(CALLBACK, get(callback::<S>))
        .route(SIGNED_IN, get(signed_in::<S>))
        .route("/v1/auth/sign-out", post(sign_out::<S>))
}

fn refused(status: StatusCode, title: &str, message: &str) -> Response {
    (status, page(title, &format!("<p>{}</p>", escape(message)))).into_response()
}

fn unavailable(title: &str, error: &impl std::fmt::Display) -> Response {
    because(error, refused(StatusCode::SERVICE_UNAVAILABLE, title, &error.to_string()))
}

pub(super) fn not_set_up() -> Response {
    refused(
        StatusCode::NOT_FOUND,
        "Sign-in is off",
        "GitHub sign-in is not set up on this control plane: its operator sets WEFT_GITHUB_CLIENT_ID and \
         WEFT_GITHUB_CLIENT_SECRET.",
    )
}

/// `GET /v1/auth/github?next=`: off to GitHub, with a `state` the browser also keeps in a cookie. A browser already
/// signed in goes straight on to where the sign-in would land (the dashboard unless `next` says), rather than
/// through GitHub again; one linking an installation of Weft's GitHub App still goes through GitHub, which says who
/// it is before the installation is linked (decision 0045).
async fn start<S: Stores>(
    State(state): State<AppState<S>>,
    headers: HeaderMap,
    Query(start): Query<std::collections::BTreeMap<String, String>>,
) -> Response {
    let Some(github) = &state.github else { return not_set_up() };
    let next = local(start.get("next").map(String::as_str));
    // An installation of Weft's GitHub App to link once GitHub says who this is (decision 0045): digits only.
    let installation =
        start.get("installation").filter(|id| id.parse::<u64>().is_ok()).cloned().unwrap_or_default();
    // Only a fresh session (decision 0072): a preview's sign-in sends a browser whose session is past its refresh
    // through GitHub again, which says afresh who they are and which organisations they are in, and skipping that
    // would send it back and forth.
    let signed_in = super::cli_login::session(&state, &headers).await.unwrap_or_else(|error| {
        tracing::warn!(
            %error,
            "a sign-in goes through GitHub: whether the browser is signed in was not read"
        );
        None
    });
    if let Some(session) = signed_in.filter(|session| session.fresh(state.clock.now()))
        && installation.is_empty()
    {
        return redirect(&landing(&next, &state.accounts().team_of(&session.user).await), &[]);
    }
    let nonce = state.tokens.issue();
    let kept = format!("{nonce}.{}.{}.{installation}", packed(next.as_str()), packed(&attribution(&start)));
    let cookie = cookies::set(OAUTH, &kept, OAUTH_SECONDS, &state.public_url);
    let url = github.authorize_url(&nonce, &format!("{}{CALLBACK}", state.public_url), SentFor::SigningIn);
    redirect(&url, &[cookie])
}

/// Where someone signed in lands: where they were going, but for one on no team whom one has asked, who says first which
/// team they act for (`join`). Not on the way to a preview, which may be open to people on no team here.
fn landing(next: &LocalPath, on: &Result<Option<Membership>, AccountError>) -> String {
    let to_a_preview = next.as_str().starts_with(weft_contracts::SIGN_IN_PATH);
    match on {
        Err(AccountError::Invited(_)) if !to_a_preview => join::before(next.as_str()),
        _ => next.as_str().to_owned(),
    }
}

fn nobody_named(error: &GitHubError) -> Response {
    match error {
        GitHubError::Refused(why) => {
            let why = format!("GitHub said {why}: start signing in again.");
            refused(StatusCode::BAD_REQUEST, "Sign-in refused", &why)
        }
        GitHubError::Unavailable(_) => unavailable("GitHub is unreachable", error),
    }
}

#[derive(Deserialize)]
struct Callback {
    code: Option<String>,
    state: Option<String>,
}

/// `GET /v1/auth/github/callback`: GitHub sends the browser back with a code; the `state` must be the one
/// this browser started with. One that confirms a request signs nobody in (`asked_at_github`).
async fn callback<S: Stores>(
    State(state): State<AppState<S>>,
    headers: HeaderMap,
    Query(back): Query<Callback>,
) -> Response {
    if let Some(request) = asked_at_github::request_of(back.state.as_deref()) {
        return asked_at_github::back(&state, &headers, request, &back.code.unwrap_or_default()).await;
    }
    let Some(github) = &state.github else { return not_set_up() };
    let started = cookies::read(&headers, OAUTH, &state.public_url).and_then(|value| value.split_once('.'));
    let (next, from, installation) = match (started, back.state.as_deref()) {
        (Some((nonce, rest)), Some(returned)) if super::same(nonce.as_bytes(), returned.as_bytes()) => {
            let mut parts = rest.splitn(3, '.');
            let (next, kept) = (parts.next().unwrap_or_default(), parts.next().unwrap_or_default());
            let installation = parts.next().and_then(|id| id.parse::<u64>().ok());
            (
                local(unpacked(next).as_deref()),
                attribution_of(&unpacked(kept).unwrap_or_default()),
                installation,
            )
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
    let user = match github.identify(&code, &format!("{}{CALLBACK}", state.public_url), None).await {
        Ok(user) => user,
        Err(error) => return nobody_named(&error),
    };
    let linked = match installation {
        Some(id) => super::github_app::link(&state, &user, id).await,
        None => Ok(()),
    };
    let token = match state.accounts().sign_in(user.clone()).await {
        Ok(token) => token,
        Err(error) => return unavailable("Sign-in failed", &error),
    };
    // A refresh (decision 0072), or signing in again: the new session takes the old one's place, which ends.
    if let Some(old) = cookies::read(&headers, SESSION, &state.public_url) {
        state.accounts().sign_out(old).await.unwrap_or_else(|error| {
            tracing::error!(login = %user.login, %error, "signed in again, and the previous session was not ended");
        });
    }
    let new_team = on_no_team_yet(&state, &user).await;
    let on = state.accounts().team_of(&user).await;
    // What someone on no team does is no team's, and least of all the first's, which is the operator's.
    if let Ok(Some(Membership { team, .. })) = &on {
        // Mint a personal code on every sign-in that has a team; attribute a new open-signup team when `ref` names one
        // (decision 0197). Errors here never block sign-in.
        attribute_signup(&state, &user.login, team, new_team, from.get("ref").map(String::as_str))
            .await
            .unwrap_or_else(|error| {
                tracing::warn!(login = %user.login, %error, "a sign-in's referral was not looked at to the end");
            });
        // A first team is a new account (issue 2573): `signed_in` fires on every sign-in, this one only here.
        if new_team {
            state.capture(team, weft_domain::funnel::USER_SIGNED_UP, std::collections::BTreeMap::new());
        }
        signed_in_event(&state, team, from);
    }
    let next = landing(&next, &on);
    let length = SESSION_LENGTH.as_secs();
    let set = [
        cookies::set(SESSION, &token, length, &state.public_url),
        cookies::set_mark(state.tokens.as_ref(), &token, length, &state.public_url),
        cookies::set(OAUTH, "", 0, &state.public_url),
    ];
    match linked {
        Ok(()) => redirect(&next, &set),
        // Signed in all the same: the page says why the installation is not the team's, and leads on.
        Err(why) => {
            let body =
                format!("<p>{}</p><p><a href=\"{}\">Carry on to Weft</a></p>", escape(&why), escape(&next));
            let mut response =
                (StatusCode::FORBIDDEN, page("The App was not connected", &body)).into_response();
            for cookie in set {
                if let Ok(value) = cookie.parse() {
                    response.headers_mut().append(header::SET_COOKIE, value);
                }
            }
            response
        }
    }
}

/// `POST /v1/auth/sign-out`: ends this browser's session, wherever its cookie is kept, clears the cookie and
/// its mark, and goes back to the dashboard (decision 0042). Only this control plane's own pages may sign a browser out:
/// a form on another site comes without the cookie, and the answer would clear it all the same.
async fn sign_out<S: Stores>(State(state): State<AppState<S>>, headers: HeaderMap) -> Response {
    if !super::auth::from_here(&headers, &state.public_url) {
        let why = "Signing out must come from this control plane's own pages.";
        return refused(StatusCode::FORBIDDEN, "Not signed out", why);
    }
    if let Some(token) = cookies::read(&headers, SESSION, &state.public_url)
        && let Err(error) = state.accounts().sign_out(token).await
    {
        return unavailable("Not signed out", &error);
    }
    let cleared = [cookies::set(SESSION, "", 0, &state.public_url), cookies::clear_mark(&state.public_url)];
    redirect("/", &cleared)
}

/// Whether a team `user` is on after this sign-in is a new one. Not known is not new: a referral may be lost to a failed
/// read, and none is made up.
async fn on_no_team_yet<S: Stores>(state: &AppState<S>, user: &GitHubUser) -> bool {
    match state.accounts().memberships(&user.account()).await {
        Ok(on) => on.is_empty(),
        Err(error) => {
            tracing::warn!(
                login = %user.login,
                %error,
                "a sign-in is not counted as referred: the teams of who signed in were not read"
            );
            false
        }
    }
}

/// Ensures `login` has a referral code, and when `new_team` attributes them under `ref_code` if it names another
/// person's code (decision 0197).
async fn attribute_signup<S: Stores>(
    state: &AppState<S>,
    login: &weft_domain::GitHubLogin,
    team: &weft_domain::TeamId,
    new_team: bool,
    ref_code: Option<&str>,
) -> Result<(), weft_application::ReferralError> {
    let referrals = state.referrals();
    let _ = referrals.ensure_code(login).await?;
    if !new_team || !state.open_sign_up {
        return Ok(());
    }
    let Some(kept) = referrals.attribute(ref_code, login, team).await? else {
        return Ok(());
    };
    state.capture(
        &weft_domain::TeamId::own(&kept.referrer),
        "referred_signup_attributed",
        std::collections::BTreeMap::from([
            ("referred_team".to_owned(), state.analytics_id(team).into()),
            (
                "code".to_owned(),
                weft_domain::Property::outside(weft_domain::Outside::ReferralCode, kept.code),
            ),
        ]),
    );
    Ok(())
}

/// The funnel's sign-in step, with where the person came from; their anonymous visits to the site join the
/// team's events when the link carried the site's visitor id. Anything else in its place is dropped.
fn signed_in_event<S: Stores>(
    state: &AppState<S>,
    team: &weft_domain::TeamId,
    mut from: std::collections::BTreeMap<String, String>,
) {
    let from_link = |text| weft_domain::Property::outside(weft_domain::Outside::Attribution, text);
    if let Some(visitor) = from.remove("visitor").filter(|visitor| is_uuid(visitor)) {
        state.capture(
            team,
            "$identify",
            std::collections::BTreeMap::from([("$anon_distinct_id".to_owned(), from_link(visitor))]),
        );
    }
    let from = from.into_iter().map(|(name, text)| (name, from_link(text))).collect();
    state.capture(team, weft_domain::funnel::SIGNED_IN, from);
}

/// Whether `visitor` is written as PostHog writes a visitor's id.
fn is_uuid(visitor: &str) -> bool {
    visitor.split('-').map(str::len).eq([8, 4, 4, 4, 12])
        && visitor.bytes().all(|byte| byte == b'-' || byte.is_ascii_hexdigit())
}

/// The title of a page that would say who is signed in, when that could not be read.
const NOT_LOOKED_UP: &str = "Could not look up who you are";

/// `GET /v1/auth/signed-in`: who this browser is signed in as, and whether they are on the team.
async fn signed_in<S: Stores>(State(state): State<AppState<S>>, headers: HeaderMap) -> Response {
    let session = match super::cli_login::session(&state, &headers).await {
        Ok(Some(session)) => session,
        Ok(None) => {
            let body =
                "<p>You are not signed in.</p><p><a href=\"/v1/auth/github\">Sign in with GitHub</a></p>";
            return page("Not signed in", body).into_response();
        }
        Err(error) => return unavailable(NOT_LOOKED_UP, &error),
    };
    let status = match state.accounts().team_of(&session.user).await {
        Ok(Some(_)) => {
            "You are a member of a team: the CLI signs in with <code>weft login</code>.".to_owned()
        }
        Err(AccountError::TooNew(too_new)) => escape(&too_new.to_string()),
        Err(invited @ AccountError::Invited(_)) => {
            format!("{}. <a href=\"{}\">Say which</a>.", escape(&invited.to_string()), join::before("/"))
        }
        Err(error) => return unavailable(NOT_LOOKED_UP, &error),
        Ok(None) => format!(
            "You are not a member of any team yet: a member can add you with <code>weft members add {}</code>.",
            escape(session.user.login.as_str())
        ),
    };
    page(
        "Signed in",
        &format!(
            "<p>Signed in with GitHub as <strong>{}</strong>.</p><p>{status}</p>",
            escape(session.user.login.as_str())
        ),
    )
    .into_response()
}

#[cfg(test)]
#[path = "sign_in_referred_tests.rs"]
mod referred_tests;

#[cfg(test)]
#[path = "sign_in_visitor_tests.rs"]
mod visitor_tests;
