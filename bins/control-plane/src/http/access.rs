//! `access.show`, `access.allow`, `access.deny` and `access.protect_production` (decision 0019): who may open
//! a project's previews, and whether production asks for sign-in too. Routers get the change with their next
//! routing table, within seconds, and check it on every request.

use std::time::Duration;

use axum::Json;
use axum::extract::rejection::JsonRejection;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use weft_contracts::{
    AccessView, ChangeAccess, CreateShareLink, ErrorCode, LONGEST_SHARE_DAYS, ProtectProduction, SHARE_PATH,
    ShareLink, ShareLinkView,
};
use weft_domain::{BranchLabel, Grantee, Project, preview_host};

use super::Team;
use super::failure::Failure;
use crate::state::{AppState, PRODUCTION_BRANCH, Stores};

fn view(project: &Project) -> AccessView {
    AccessView {
        project: project.name.to_string(),
        allowed: project.access.grantees().iter().map(ToString::to_string).collect(),
        protect_production: project.access.protect_production,
    }
}

pub(super) async fn show<S: Stores>(
    State(state): State<AppState<S>>,
    Team(team): Team,
    Path(name): Path<String>,
) -> Result<Json<AccessView>, Failure> {
    Ok(Json(view(&state.projects().get(&team, &name).await?)))
}

pub(super) async fn allow<S: Stores>(
    State(state): State<AppState<S>>,
    Team(team): Team,
    Path(name): Path<String>,
    body: Result<Json<ChangeAccess>, JsonRejection>,
) -> Result<Json<AccessView>, Failure> {
    let Json(input) = body?;
    let who = Grantee::parse(&input.who).map_err(weft_application::ProjectError::from)?;
    let project = state
        .projects()
        .change_access(&team, &name, |policy| {
            policy.allow(&who);
        })
        .await?;
    Ok(Json(view(&project)))
}

pub(super) async fn deny<S: Stores>(
    State(state): State<AppState<S>>,
    Team(team): Team,
    Path(name): Path<String>,
    body: Result<Json<ChangeAccess>, JsonRejection>,
) -> Result<Json<AccessView>, Failure> {
    let Json(input) = body?;
    let who = Grantee::parse(&input.who).map_err(weft_application::ProjectError::from)?;
    let project = state
        .projects()
        .change_access(&team, &name, |policy| {
            policy.deny(&who);
        })
        .await?;
    Ok(Json(view(&project)))
}

pub(super) async fn protect_production<S: Stores>(
    State(state): State<AppState<S>>,
    Team(team): Team,
    Path(name): Path<String>,
    body: Result<Json<ProtectProduction>, JsonRejection>,
) -> Result<Json<AccessView>, Failure> {
    let Json(input) = body?;
    let protect = match input.protect.trim().to_ascii_lowercase().as_str() {
        "on" | "true" | "yes" => true,
        "off" | "false" | "no" => false,
        other => {
            return Err(Failure::new(ErrorCode::InvalidInput, format!("`{other}` is not on or off")));
        }
    };
    let project = state
        .projects()
        .change_access(&team, &name, |policy| {
            policy.protect_production = protect;
        })
        .await?;
    Ok(Json(view(&project)))
}

/// `share.create` (decision 0020): a link to one branch's preview, signed, good until it runs out, for a
/// project that lets share links in.
pub(super) async fn share<S: Stores>(
    State(state): State<AppState<S>>,
    Team(team): Team,
    Path(name): Path<String>,
    body: Result<Json<CreateShareLink>, JsonRejection>,
) -> Result<(StatusCode, Json<ShareLinkView>), Failure> {
    let Json(input) = body?;
    let project = state.projects().get(&team, &name).await?;
    if !project.access.share_links {
        return Err(Failure::new(
            ErrorCode::Conflict,
            format!(
                "share links are off for {name}: turn them on with `weft access allow {name} share-links`"
            ),
        ));
    }
    let days = match input.days.as_deref().map(str::trim) {
        None | Some("") => 7,
        Some(text) => {
            text.parse::<u64>().ok().filter(|days| (1..=LONGEST_SHARE_DAYS).contains(days)).ok_or_else(
                || {
                    Failure::new(
                        ErrorCode::InvalidInput,
                        format!("`{text}` is not a number of days from 1 to 30"),
                    )
                },
            )?
        }
    };
    let branch = input.branch.unwrap_or_else(|| PRODUCTION_BRANCH.to_owned());
    let host = preview_host(&BranchLabel::from_branch(&branch), &project.name, &state.domains.previews);
    let now = state.clock.now();
    let link = ShareLink {
        kind: ShareLink::KIND.to_owned(),
        project: project.id.to_string(),
        issued_at: now.as_millis(),
        expires_at: now.plus(Duration::from_secs(days * 24 * 3600)).as_millis(),
    };
    let token = link.encode(|json| state.signer.sign(json));
    let url = format!("https://{host}{SHARE_PATH}?link={token}");
    Ok((StatusCode::CREATED, Json(ShareLinkView { url, expires_at: link.expires_at })))
}
