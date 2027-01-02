//! `members.add`, `members.list`, `members.remove` and `auth.whoami` (decision 0013).

use axum::extract::rejection::JsonRejection;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::Response;
use axum::{Extension, Json};
use weft_application::{AccountError, JOIN_PATH};
use weft_contracts::{AddMember, ErrorCode, MemberAdded, MemberList, MemberRemoved, MemberView, WhoAmI};
use weft_domain::{Caller, TeamId};

use super::Team;
use super::failure::Failure;
use crate::analytics::removal;
use crate::state::{AppState, Stores};

pub(super) async fn add<S: Stores>(
    State(state): State<AppState<S>>,
    Team(team): Team,
    Extension(caller): Extension<Caller>,
    body: Result<Json<AddMember>, JsonRejection>,
) -> Result<(StatusCode, Json<MemberAdded>), Failure> {
    let Json(input) = body?;
    let answer = added(&state, &team, &input.login, &caller).await?;
    let status = if answer.added { StatusCode::CREATED } else { StatusCode::OK };
    Ok((status, Json(answer)))
}

/// Adds `login` to `team`, as `caller` asked, or asks them onto it: what came of it.
pub(super) async fn added<S: Stores>(
    state: &AppState<S>,
    team: &TeamId,
    login: &str,
    caller: &Caller,
) -> Result<MemberAdded, AccountError> {
    let added = state.accounts().add_or_invite(team, login, caller).await?;
    // Where they say yes, to send them: they hear of it nowhere else.
    let join_at = added.invited.then(|| format!("{}{JOIN_PATH}", state.public_url));
    Ok(MemberAdded { login: added.login.to_string(), added: added.new, join_at })
}

pub(super) async fn list<S: Stores>(
    State(state): State<AppState<S>>,
    Team(team): Team,
) -> Result<Json<MemberList>, Failure> {
    let mut members: Vec<MemberView> =
        state.accounts().members(&team).await?.iter().map(MemberView::of).collect();
    members.extend(state.accounts().invitations(&team).await?.iter().map(MemberView::invited));
    Ok(Json(MemberList { members }))
}

pub(super) async fn remove<S: Stores>(
    State(state): State<AppState<S>>,
    Team(team): Team,
    Path(login): Path<String>,
) -> Result<Response, Failure> {
    let (login, removed) = state.accounts().remove_member(&team, &login).await?;
    Ok(removal(removed, MemberRemoved { login: login.to_string(), removed }))
}

pub(super) async fn whoami<S: Stores>(
    State(state): State<AppState<S>>,
    Team(team): Team,
    Extension(caller): Extension<Caller>,
) -> Result<Json<WhoAmI>, Failure> {
    let on = WhoAmI {
        login: None,
        operator: false,
        team: Some(team.to_string()),
        analytics_id: Some(state.analytics_id(&team).to_string()),
        agent: None,
        bills: state.stripe.is_some(),
        mails: state.mails(),
        apps_domain: Some(state.domains.platform.clone()),
        demo: None,
    };
    Ok(Json(match caller {
        Caller::Operator => WhoAmI { operator: true, ..on },
        Caller::Member(login) => WhoAmI { login: Some(login.to_string()), ..on },
        // An agent token says what it reaches and until when, as the list shows it.
        Caller::Agent { id, of, .. } => {
            let tokens = state.accounts().tokens(&team).await?;
            let agent = tokens.iter().find(|token| token.id == id).map(super::tokens::view);
            WhoAmI { login: of.map(|login| login.to_string()), agent, ..on }
        }
        // As the list shows it too: a client let in to read alone, which is not the member who let it in.
        Caller::Reader { id, of, .. } => {
            let tokens = state.accounts().tokens(&team).await?;
            let agent = match tokens.iter().find(|token| token.id == id) {
                Some(token) => Some(super::tokens::view_with_names(&state, &team, token).await?),
                None => None,
            };
            WhoAmI { login: Some(of.to_string()), agent, ..on }
        }
        // Held off before it gets here; said again so no change there can make an app's key say it is someone.
        Caller::App(_) => {
            return Err(Failure::new(ErrorCode::Forbidden, weft_domain::AppRefused::NotForApps.to_string()));
        }
        // Answered from the demo's own samples, long before.
        Caller::Demo => return Err(Failure::new(ErrorCode::Forbidden, crate::demo::NO_FURTHER)),
    }))
}

#[cfg(test)]
#[path = "members_tests.rs"]
mod tests;
