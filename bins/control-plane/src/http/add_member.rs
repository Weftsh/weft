//! Adding a member from the dashboard (decision 0042). Whoever is added sees and changes everything the team has, so a
//! browser's session is not enough for it: the form on Team > Members posts here, GitHub confirms who pressed its button
//! (`asked_at_github`), and only then are they added. The API's `members.add` is refused to a session.

use axum::Router;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::post;
use weft_application::AccountError;
use weft_contracts::MemberAdded;
use weft_domain::asked_at_github::{AskedFor, MemberAsked};
use weft_domain::{Caller, GitHubAccount, GitHubLogin, TeamId};

use super::cli_login::session;
use super::pages::{escape, form_field, page};
use super::{asked_at_github, members};
use crate::audit::{self, Asked, Done};
use crate::errors::because;
use crate::state::{AppState, Stores};

/// Where the dashboard's form posts (`ADD_MEMBER_URL` in `@weft/sdk`).
const ADD_PATH: &str = "/v1/auth/members";
const BACK: &str = "<a href=\"/team/?tab=members\">Back to your team</a>";
/// How a person asks again, once GitHub confirmed nothing.
pub(super) const AGAIN: &str = "Start again from <a href=\"/team/?tab=members\">your team</a>.";

pub(super) fn routes<S: Stores>() -> Router<AppState<S>> {
    Router::new().route(ADD_PATH, post(ask::<S>))
}

/// `POST /v1/auth/members`, from this control plane's own page (`auth::hold_sessions_to_own_pages`): a member goes on to
/// GitHub, which confirms that it is they. Nobody is added yet.
async fn ask<S: Stores>(State(state): State<AppState<S>>, headers: HeaderMap, body: String) -> Response {
    let signed_in = match session(&state, &headers).await {
        Ok(Some(signed_in)) => signed_in,
        Ok(None) => {
            let again =
                "<a href=\"/v1/auth/github?next=/team/%3Ftab=members\">Sign in with GitHub</a> again.";
            return not_added(StatusCode::UNAUTHORIZED, "This browser is no longer signed in", again);
        }
        Err(error) => return unavailable(&error),
    };
    let login = match GitHubLogin::parse(&form_field(&body, "login").unwrap_or_default()) {
        Ok(login) => login.to_string(),
        Err(error) => {
            // The error has what was typed between backticks: as code here, whatever else is in it.
            let why = escape(&error.to_string()).replacen('`', "<code>", 1).replacen('`', "</code>", 1);
            return not_added(StatusCode::BAD_REQUEST, &why, BACK);
        }
    };
    let account = signed_in.user.account();
    match state.accounts().team_of(&signed_in.user).await {
        Ok(Some(on)) => {
            asked_at_github::send(&state, AskedFor::Member(MemberAsked { login }), &account, &on.team)
        }
        Ok(None) | Err(AccountError::TooNew(_) | AccountError::Invited(_)) => {
            let why = format!("{} is not on a team", account.login());
            not_added(StatusCode::FORBIDDEN, &why, BACK)
        }
        Err(error) => unavailable(&error),
    }
}

/// Adds whom `account`, whom GitHub named as who asked, asked onto `team`, as `members.add` does. No layer sees a page's
/// change, so what they do for that operation is done here: the activity log, the event, and word to the team's servers.
pub(super) async fn confirmed<S: Stores>(
    state: &AppState<S>,
    asked: &MemberAsked,
    account: &GitHubAccount,
    team: &TeamId,
) -> Result<MemberAdded, Response> {
    let caller = Caller::Member(account.login().clone());
    let added =
        members::added(state, team, &asked.login, &caller).await.map_err(|error| unavailable(&error))?;
    let (operation, path) = ("members.add", "/v1/members");
    let entry = Asked { team, caller: &caller, through: None, operation, path };
    audit::write(state, &entry, Done::Change { not: None, also: String::new() }).await;
    state.capture(team, operation, [("by".to_owned(), "member".to_owned())].into());
    state.changes.announce(Some(team)).await;
    Ok(added)
}

/// The page the browser ends on, with what came of it. Loaded again, it says the same and adds nobody.
pub(super) fn done(added: &MemberAdded) -> Response {
    let mut said = escape(&added.said());
    if let Some(at) = added.join_at.as_deref().map(escape) {
        said = said.replace(&at, &format!("<a href=\"{at}\">{at}</a>"));
    }
    let title = match added {
        MemberAdded { added: true, join_at: None, .. } => "Added to your team",
        MemberAdded { join_at: Some(_), .. } => "Asked onto your team",
        MemberAdded { .. } => "On your team already",
    };
    let body = format!("<p>{said}</p><p>{BACK}</p>");
    ([(header::CACHE_CONTROL, "no-store")], page(title, &body)).into_response()
}

/// Why nobody was added, and what to do, both HTML.
fn not_added(status: StatusCode, why: &str, then: &str) -> Response {
    (status, page("Nobody was added", &format!("<p>{why}.</p><p>{then}</p>"))).into_response()
}

fn unavailable(error: &AccountError) -> Response {
    because(error, not_added(StatusCode::SERVICE_UNAVAILABLE, &escape(&error.to_string()), AGAIN))
}
