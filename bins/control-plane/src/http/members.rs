//! `members.add`, `members.list`, `members.remove` and `auth.whoami` (decision 0013).

use axum::extract::rejection::JsonRejection;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::Response;
use axum::{Extension, Json};
use weft_contracts::{AddMember, ErrorCode, MemberAdded, MemberList, MemberRemoved, MemberView, WhoAmI};
use weft_domain::Caller;

use super::Team;
use super::failure::Failure;
use crate::analytics::removal;
use crate::state::{AppState, Stores};

pub(super) async fn add<S: Stores>(
    State(state): State<AppState<S>>,
    Team(team): Team,
    body: Result<Json<AddMember>, JsonRejection>,
) -> Result<(StatusCode, Json<MemberAdded>), Failure> {
    let Json(input) = body?;
    let (login, added) = state.accounts().add_member(&team, &input.login).await?;
    let status = if added { StatusCode::CREATED } else { StatusCode::OK };
    Ok((status, Json(MemberAdded { login: login.to_string(), added })))
}

pub(super) async fn list<S: Stores>(
    State(state): State<AppState<S>>,
    Team(team): Team,
) -> Result<Json<MemberList>, Failure> {
    let members = state.accounts().members(&team).await?;
    Ok(Json(MemberList { members: members.iter().map(MemberView::of).collect() }))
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
    let (bills, mails) = (state.stripe.is_some(), state.mails());
    Ok(Json(match caller {
        Caller::Operator => WhoAmI { login: None, operator: true, agent: None, bills, mails },
        Caller::Member(login) => {
            WhoAmI { login: Some(login.to_string()), operator: false, agent: None, bills, mails }
        }
        // An agent token says what it reaches and until when, as the list shows it.
        Caller::Agent { id, of, .. } => {
            let tokens = state.accounts().tokens(&team).await?;
            let agent = tokens.iter().find(|token| token.id == id).map(super::tokens::view);
            WhoAmI { login: of.map(|login| login.to_string()), operator: false, agent, bills, mails }
        }
        // Held off before it gets here; said again so no change there can make an app's key say it is someone.
        Caller::App(_) => {
            return Err(Failure::new(ErrorCode::Forbidden, weft_domain::AppRefused::NotForApps.to_string()));
        }
    }))
}
