//! Weft's GitHub App (decision 0045): the repositories it reads for a team (`github.repositories`), the page
//! GitHub sends a browser to once the App is installed, linking that installation to the installer's team as
//! they sign in, and the token a server's build of a private repository is cloned with.

use axum::Json;
use axum::extract::{Query, State};
use axum::http::{StatusCode, header};
use axum::response::{Html, IntoResponse, Response};
use serde::Deserialize;
use weft_application::AppError;
use weft_contracts::{ErrorCode, GitHubRepositories, GitHubRepository};
use weft_domain::{GitHubUser, ProjectId, RepoRef, RepoToken, TeamId};
use weft_ports::{GitHubError, Linked, NewLogLine};

use super::failure::Failure;
use super::pages::{escape, page};
use super::team::Team;
use crate::audit;
use crate::state::{AppState, Stores};

/// Where GitHub sends a browser once someone installs the App: the App's "Setup URL".
pub(super) const INSTALLED: &str = "/v1/github/installed";

impl From<AppError> for Failure {
    fn from(error: AppError) -> Self {
        let code = match &error {
            AppError::Refused(_) => ErrorCode::Forbidden,
            AppError::GitHub(GitHubError::Refused(_)) => ErrorCode::NotFound,
            AppError::GitHub(GitHubError::Unavailable(_)) | AppError::Store(_) => ErrorCode::Unavailable,
        };
        Self::new(code, error.to_string())
    }
}

const NOT_SET_UP: &str = "Weft's GitHub App is not set up on this control plane: its operator sets \
                          WEFT_GITHUB_APP_ID, WEFT_GITHUB_APP_SLUG and WEFT_GITHUB_APP_KEY";

fn not_set_up() -> Failure {
    Failure::new(ErrorCode::NotFound, NOT_SET_UP)
}

/// `GET /v1/github/repositories`: what the team's installations cover, and where to install the App on more.
pub(super) async fn repositories<S: Stores>(
    State(state): State<AppState<S>>,
    Team(team): Team,
) -> Result<Json<GitHubRepositories>, Failure> {
    let Some(app) = &state.weft_app else { return Err(not_set_up()) };
    let listed = app.apps().repositories(&team).await?;
    let repositories = listed
        .repositories
        .into_iter()
        .map(|r| GitHubRepository {
            repo: r.repo.to_string(),
            private: r.private,
            default_branch: r.default_branch,
        })
        .collect();
    Ok(Json(GitHubRepositories { install_url: listed.install_url, repositories }))
}

#[derive(Debug, Deserialize)]
pub(super) struct Installed {
    installation_id: Option<u64>,
    setup_action: Option<String>,
}

fn plain(status: StatusCode, title: &str, message: &str) -> Response {
    (status, Html(page(title, &format!("<p>{}</p>", escape(message))))).into_response()
}

/// `GET /v1/github/installed?installation_id=&setup_action=`: GitHub sends the browser here once the App is
/// installed. The id in the address proves nothing (anyone can type it), so the browser signs in with GitHub
/// again, carrying it, and the installation is linked only once GitHub says who they are.
pub(super) async fn installed<S: Stores>(
    State(state): State<AppState<S>>,
    Query(back): Query<Installed>,
) -> Response {
    if state.weft_app.is_none() {
        return plain(StatusCode::NOT_FOUND, "The App is not set up", NOT_SET_UP);
    }
    if back.setup_action.as_deref() == Some("request") {
        let why = "GitHub sent your request to install the App to an admin of the account. Once one approves it, \
                   they connect it to your team from the dashboard.";
        return plain(StatusCode::OK, "Request sent", why);
    }
    let Some(id) = back.installation_id else {
        return plain(
            StatusCode::BAD_REQUEST,
            "No installation",
            "GitHub did not say which installation this was.",
        );
    };
    let to = format!("/v1/auth/github?next=/&installation={id}");
    (StatusCode::SEE_OTHER, [(header::LOCATION, to)]).into_response()
}

/// Links installation `id` to the team of `user`, who signed in with GitHub just now; what to tell them when it
/// may not be linked.
pub(super) async fn link<S: Stores>(state: &AppState<S>, user: &GitHubUser, id: u64) -> Result<(), String> {
    let Some(app) = &state.weft_app else { return Err(NOT_SET_UP.to_owned()) };
    let on = state.accounts().team_of(user).await.map_err(|e| e.to_string())?;
    let Some(on) = on else {
        return Err(format!(
            "{} is on no team here, so the App's installation was not connected: a member adds you first.",
            user.login.as_str()
        ));
    };
    if app.apps().link(user, &on.team, id).await.map_err(|e| e.to_string())? == Linked::Now {
        let what = format!("connected installation {id} of Weft's GitHub App");
        audit::on_a_page(state, &on.team, &on.login, what).await;
    }
    Ok(())
}

/// The team whose installation sent a delivery, when the delivery names one: `Ok(None)` for a repository's own
/// webhook, which names none.
pub(super) async fn team_of_delivery<S: Stores>(
    state: &AppState<S>,
    installation: Option<u64>,
) -> Result<Option<Option<TeamId>>, Failure> {
    let (Some(app), Some(id)) = (&state.weft_app, installation) else { return Ok(None) };
    Ok(Some(app.apps().team_of(id).await?))
}

/// Forgets an installation GitHub says was uninstalled.
pub(super) async fn uninstalled<S: Stores>(state: &AppState<S>, id: u64) -> Result<bool, Failure> {
    let Some(app) = &state.weft_app else { return Ok(false) };
    Ok(app.apps().uninstalled(id).await?)
}

/// The token a build of `repo` for `team` is cloned with. When GitHub will not give one for an installation the
/// team has on the repository's account, the build's log says why, and it clones as anyone would.
pub(super) async fn token_for_build<S: Stores>(
    state: &AppState<S>,
    team: &TeamId,
    project: &ProjectId,
    revision: &str,
    repo: &RepoRef,
) -> Option<RepoToken> {
    let app = state.weft_app.as_ref()?;
    match app.apps().token_for(team, repo).await {
        Ok(token) => token,
        Err(error) => {
            let text = format!(
                "Weft's GitHub App could not give a token for {repo} ({}): cloning it as anyone would, which works \
                 only while it is public",
                crate::github_app::why_no_token(&error)
            );
            let line = NewLogLine {
                revision: revision.to_owned(),
                process: "build".to_owned(),
                at: state.clock.now(),
                text,
            };
            // The note is for a person reading the log; the build goes on whether or not it was kept.
            let _ = state.logs().record(project, vec![line]).await;
            None
        }
    }
}
