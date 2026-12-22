//! `access.show`, `access.allow`, `access.deny` and `access.protect_production` (decision 0019): who may open
//! a project's previews, and whether production asks for sign-in too; `access.private`, whether it has a public
//! address at all (decision 0167); and `access.share`. Routers get the change with their next routing table, within
//! seconds, and check it on every request.

use std::time::Duration;

use axum::extract::rejection::JsonRejection;
use axum::extract::{Extension, Path, State};
use axum::http::StatusCode;
use axum::routing::{get, post, put};
use axum::{Json, Router};
use weft_contracts::{
    AccessView, ChangeAccess, CreateShareLink, ErrorCode, LONGEST_SHARE_DAYS, ProtectProduction, SHARE_PATH,
    SetPrivate, ShareLink, ShareLinkView,
};
use weft_domain::{BranchLabel, Caller, GitHubLogin, Grantee, Project, preview_host};

use super::Team;
use super::failure::Failure;
use crate::state::{AppState, Stores};

pub(super) fn routes<S: Stores>() -> Router<AppState<S>> {
    Router::new()
        .route("/v1/projects/{name}/access", get(show::<S>))
        .route("/v1/projects/{name}/access/allow", post(allow::<S>))
        .route("/v1/projects/{name}/access/deny", post(deny::<S>))
        .route("/v1/projects/{name}/access/production", put(protect_production::<S>))
        .route("/v1/projects/{name}/access/private", put(private::<S>))
        .route("/v1/projects/{name}/share", post(share::<S>))
}

fn view(project: &Project) -> AccessView {
    AccessView {
        project: project.name.to_string(),
        allowed: project.access.grantees().iter().map(ToString::to_string).collect(),
        protect_production: project.access.protect_production,
        private: project.access.private,
    }
}

async fn show<S: Stores>(
    State(state): State<AppState<S>>,
    Team(team): Team,
    Path(name): Path<String>,
) -> Result<Json<AccessView>, Failure> {
    Ok(Json(view(&state.projects().get(&team, &name).await?)))
}

async fn allow<S: Stores>(
    State(state): State<AppState<S>>,
    Team(team): Team,
    Path(name): Path<String>,
    body: Result<Json<ChangeAccess>, JsonRejection>,
) -> Result<Json<AccessView>, Failure> {
    let Json(input) = body?;
    let who = Grantee::parse(&input.who).map_err(weft_application::ProjectError::from)?;
    // A login the policy starts to name means whoever has it now, not who it meant the last time it was named.
    if let Grantee::User(login) = &who
        && let Ok(login) = GitHubLogin::parse(login)
    {
        let project = state.projects().get(&team, &name).await?;
        if !project.access.github_users.contains(login.as_str()) {
            state.accounts().forget_named(&project.id, &login).await?;
        }
    }
    let project = state
        .projects()
        .change_access(&team, &name, |policy| {
            policy.allow(&who);
        })
        .await?;
    Ok(Json(view(&project)))
}

async fn deny<S: Stores>(
    State(state): State<AppState<S>>,
    Team(team): Team,
    Path(name): Path<String>,
    body: Result<Json<ChangeAccess>, JsonRejection>,
) -> Result<Json<AccessView>, Failure> {
    let Json(input) = body?;
    let who = match Grantee::parse(&input.who) {
        Ok(who) => who,
        // Words of a later release's, which no person can name otherwise, are taken off as the policy holds them.
        Err(wrong) => state
            .projects()
            .get(&team, &name)
            .await?
            .access
            .unread_named(&input.who)
            .ok_or(weft_application::ProjectError::from(wrong))?,
    };
    let project = state
        .projects()
        .change_access(&team, &name, |policy| {
            policy.deny(&who);
        })
        .await?;
    Ok(Json(view(&project)))
}

async fn protect_production<S: Stores>(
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

/// `access.private` (decision 0167): no public address, so no visitor reaches the project, only the projects in a
/// network with it, and it spreads no more; or its address back. Refused while it has custom domains, which a private
/// project cannot keep; a domain added as it is made private is never routed, as routers leave its domains out.
async fn private<S: Stores>(
    State(state): State<AppState<S>>,
    Team(team): Team,
    Path(name): Path<String>,
    body: Result<Json<SetPrivate>, JsonRejection>,
) -> Result<Json<AccessView>, Failure> {
    let Json(input) = body?;
    let private = weft_application::networks::on_or_off(&input.private).ok_or_else(|| {
        Failure::new(ErrorCode::InvalidInput, format!("`{}` is not on or off", input.private.trim()))
    })?;
    if private {
        let project = state.projects().get(&team, &name).await?;
        if let Some(domain) = state.custom_domains().list(&project).await?.first() {
            return Err(Failure::new(
                ErrorCode::Conflict,
                format!(
                    "{name} answers on {domain}: remove its custom domains first, as a private project has no \
                     public address"
                ),
            ));
        }
    }
    let project = state
        .projects()
        .change_access(&team, &name, |policy| {
            policy.private = private;
        })
        .await?;
    if private {
        // It runs on its home alone from here on, so its spreads give their servers' memory back. One this misses (made as
        // the policy changed, or in a store that does not answer now) the moves loop ends.
        let _ = state.moving(&team).end_unrouted_spreads(&*state.reports).await;
    }
    Ok(Json(view(&project)))
}

/// `share.create` (decision 0020): a link to one branch's preview, signed, good until it runs out, for a
/// project that lets share links in.
async fn share<S: Stores>(
    State(state): State<AppState<S>>,
    Team(team): Team,
    Extension(caller): Extension<Caller>,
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
    let branch = input.branch.unwrap_or_else(|| project.production_branch.clone());
    let host = preview_host(
        &BranchLabel::from_branch(&branch),
        &project.name,
        &weft_domain::project_scope(&project.id),
        &state.domains.previews,
    );
    // Kept before it is signed, so no link is ever out that the team cannot see or revoke (decision 0186).
    let lasts = Duration::from_secs(days * 24 * 3600);
    let record = state.share_links().make(&project.id, &branch, &caller.named(), lasts).await?;
    let link = ShareLink {
        kind: ShareLink::KIND.to_owned(),
        project: project.id.to_string(),
        issued_at: record.made_at.as_millis(),
        expires_at: record.expires_at.as_millis(),
        id: Some(record.id.clone()),
    };
    let token = link.encode(|json| state.signer.sign(json));
    let url = format!("https://{host}{SHARE_PATH}?link={token}");
    Ok((StatusCode::CREATED, Json(ShareLinkView { url, expires_at: link.expires_at, id: record.id })))
}
