//! `/v1/auth/join`: the page where someone asked onto a team says yes, or starts one of their own instead (decision
//! 0219). Where anyone may sign up anyone may ask them, so the page says who did and who
//! is on the team, and nobody is on it before they press its button: what they then make there is everyone's on it.

use axum::Router;
use axum::extract::{RawQuery, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use weft_application::{AccountError, JOIN_PATH};
use weft_contracts::SIGN_IN_PATH;
use weft_domain::{GitHubUser, Invitation, LocalPath, Member, Membership, TeamId};

use super::cli_login::session;
use super::pages::{escape, form_field, going_on, page, query_value};
use crate::audit;
use crate::errors::because;
use crate::state::{AppState, Stores};

/// How many of a team's members the page names; the rest are counted.
const NAMED: usize = 5;

pub(super) fn routes<S: Stores>() -> Router<AppState<S>> {
    Router::new().route(JOIN_PATH, get(ask::<S>).post(answer::<S>))
}

fn see_other(to: &str) -> Response {
    (StatusCode::SEE_OTHER, [(header::LOCATION, to.to_owned())]).into_response()
}

fn said(status: StatusCode, title: &str, message: &str, next: &LocalPath) -> Response {
    let body = format!(
        "<p>{}</p><p><a href=\"{}\">Carry on to Weft</a></p>",
        escape(message),
        escape(next.as_str())
    );
    (status, page(title, &body)).into_response()
}

/// Seconds the page that goes on to a preview waits: its server hears of its team's new member first.
const HEARD: u8 = 2;

/// On to `next` from the page's form, by a page that goes there itself: it may end at a preview's own host or at GitHub.
fn go_on(next: &LocalPath) -> Response {
    let wait = if next.as_str().starts_with(SIGN_IN_PATH) { HEARD } else { 0 };
    going_on("You are on the team", next.as_str(), wait)
}

/// The page, coming back to `next` once it is answered.
pub(super) fn before(next: &str) -> String {
    format!("{JOIN_PATH}?next={}", query_value(next))
}

/// Where a browser signed in as `user` goes before `next`: this page, for someone on no team whom one has asked.
pub(super) async fn asked_first<S: Stores>(
    state: &AppState<S>,
    user: &GitHubUser,
    next: &str,
) -> Option<Response> {
    let on = state.accounts().team_of(user).await;
    matches!(on, Err(AccountError::Invited(_))).then(|| see_other(&before(next)))
}

/// `next`, if it is a path here; the dashboard otherwise.
fn next_of(fields: &str) -> LocalPath {
    form_field(fields, "next").as_deref().and_then(LocalPath::parse).unwrap_or_else(LocalPath::root)
}

/// A form of the page: one button, and what it answers.
fn button(field: (&str, &str), next: &LocalPath, says: &str) -> String {
    let (name, value) = field;
    format!(
        "<form method=\"post\" action=\"{JOIN_PATH}\"><input type=\"hidden\" name=\"{name}\" value=\"{}\">\
         <input type=\"hidden\" name=\"next\" value=\"{}\"><button type=\"submit\">{}</button></form>",
        escape(value),
        escape(next.as_str()),
        escape(says)
    )
}

/// Who is on the team that asks, in words.
fn on_it(members: &[Member]) -> String {
    let named: Vec<String> = members
        .iter()
        .take(NAMED)
        .map(|m| format!("<strong>{}</strong>", escape(m.login.as_str())))
        .collect();
    let more = members.len().saturating_sub(NAMED);
    match more {
        0 => named.join(", "),
        more => format!("{} and {more} more", named.join(", ")),
    }
}

async fn offer<S: Stores>(
    state: &AppState<S>,
    asked: &Invitation,
    next: &LocalPath,
) -> Result<String, AccountError> {
    let members = state.accounts().members(&asked.team).await?;
    let join = button(("team", asked.team.as_str()), next, &format!("Join {}'s team", asked.by));
    Ok(format!(
        "<p><strong>{}</strong> asked you onto their team (<code>{}</code>). On it: {}.</p>{join}",
        escape(&asked.by),
        escape(asked.team.as_str()),
        on_it(&members)
    ))
}

/// `GET /v1/auth/join?next=`: sign in first if needed, then each team that asked, with a button of its own. With none
/// to answer, on to `next`.
async fn ask<S: Stores>(
    State(state): State<AppState<S>>,
    headers: HeaderMap,
    RawQuery(query): RawQuery,
) -> Response {
    let next = next_of(&query.unwrap_or_default());
    let signed_in = match session(&state, &headers).await {
        Ok(Some(signed_in)) => signed_in,
        Ok(None) => {
            return see_other(&format!("/v1/auth/github?next={}", query_value(&before(next.as_str()))));
        }
        Err(error) => return unavailable(&error, &next),
    };
    match offers(&state, &signed_in.user, &next).await {
        Ok(Some(body)) => page("You are asked onto a team", &body).into_response(),
        Ok(None) => see_other(next.as_str()),
        Err(error) => unavailable(&error, &next),
    }
}

/// The page's body for `user`, or `None` when nobody has asked them.
async fn offers<S: Stores>(
    state: &AppState<S>,
    user: &GitHubUser,
    next: &LocalPath,
) -> Result<Option<String>, AccountError> {
    let account = user.account();
    let asked = state.accounts().invited(&account).await?;
    if asked.is_empty() {
        return Ok(None);
    }
    let mut body =
        format!("<p>Signed in with GitHub as <strong>{}</strong>.</p>", escape(user.login.as_str()));
    for invitation in &asked {
        body.push_str(&offer(state, invitation, next).await?);
    }
    if state.accounts().memberships(&account).await?.is_empty() {
        body.push_str(
            "<p>You then act for that team: what you deploy and connect here is the whole team's, and everyone on it \
             can see and change it.</p>",
        );
        if state.open_sign_up {
            body.push_str(
                "<p>Or start a team that is yours alone, and join another later, on this page:</p>",
            );
            body.push_str(&button(("own", "yes"), next, "Start a team of my own"));
        }
    } else {
        body.push_str(
            "<p>You go on acting for the team you are on. Joining another lets you open its previews.</p>",
        );
    }
    Ok(Some(body))
}

/// `POST /v1/auth/join`: the person's answer, from this control plane's own page (`auth::hold_sessions_to_own_pages`):
/// on the team that asked, or on one of their own, and on to where they were going (`go_on`).
async fn answer<S: Stores>(State(state): State<AppState<S>>, headers: HeaderMap, body: String) -> Response {
    let next = next_of(&body);
    let signed_in = match session(&state, &headers).await {
        Ok(Some(signed_in)) => signed_in,
        Ok(None) => {
            return said(StatusCode::UNAUTHORIZED, "Not signed in", "Sign in with GitHub again.", &next);
        }
        Err(error) => return unavailable(&error, &next),
    };
    let user = &signed_in.user;
    let team = form_field(&body, "team").and_then(|team| TeamId::parse(&team).ok());
    let own = team.is_none() && form_field(&body, "own").is_some();
    // Asked for once more, by a second click or by hand, it is no news to the team they are on.
    if own {
        match state.accounts().memberships(&user.account()).await {
            Ok(on) if on.is_empty() => {}
            Ok(_) => return go_on(&next),
            Err(error) => return unavailable(&error, &next),
        }
    }
    let on = match team {
        Some(team) => state.accounts().join(&user.account(), &team).await,
        None if own => state.accounts().found(user).await.map(Some),
        None => Ok(None),
    };
    match on {
        Ok(Some(on)) => {
            joined(&state, &on).await;
            go_on(&next)
        }
        Ok(None) => {
            let why = "That invitation is no longer open: ask whoever sent it to add you again.";
            said(StatusCode::GONE, "Not joined", why, &next)
        }
        Err(error @ (AccountError::TooNew(_) | AccountError::NotAMember(_))) => {
            said(StatusCode::FORBIDDEN, "Not joined", &error.to_string(), &next)
        }
        Err(error) => unavailable(&error, &next),
    }
}

/// The team's activity says who came, and its servers hear who may open its previews now.
async fn joined<S: Stores>(state: &AppState<S>, on: &Membership) {
    audit::on_a_page(state, &on.team, &on.login, "joined the team".to_owned()).await;
    state.changes.announce(Some(&on.team)).await;
}

fn unavailable(error: &AccountError, next: &LocalPath) -> Response {
    because(error, said(StatusCode::SERVICE_UNAVAILABLE, "Not joined", &error.to_string(), next))
}

#[cfg(test)]
#[path = "join_tests.rs"]
mod tests;
