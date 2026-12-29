//! GitHub's webhook (`weft_contracts::WEBHOOK_ROUTES`): a push deploys the pushed branch at its commit, and a
//! pull request gets a comment saying where its preview is (decision 0032). A delivery from an installation of
//! Weft's GitHub App reaches only the projects of the team that linked it, and one saying the App was
//! uninstalled unlinks it (decision 0045); a repository's own webhook reaches every project on the repository.
//!
//! The delivery's only credential is its signature: `X-Hub-Signature-256` is HMAC-SHA256 of the exact body
//! under the webhook secret, checked in constant time before the body is even parsed.

use axum::Json;
use axum::body::Bytes;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use serde::Deserialize;
use serde_json::{Value, json};
use weft_application::BuildError;
use weft_contracts::ErrorCode;
use weft_ports::{ActivityStore, JobQueueError};

use super::failure::Failure;
use super::github_deleted;
use crate::state::{AppState, Stores};

#[derive(Debug, Deserialize)]
struct Push {
    #[serde(rename = "ref")]
    reference: String,
    after: String,
    #[serde(default)]
    deleted: bool,
    repository: Repository,
    #[serde(default)]
    installation: Option<InstallationRef>,
    /// The pushed branch's newest commit; absent or null for a deleted branch.
    #[serde(default)]
    head_commit: Option<HeadCommit>,
}

#[derive(Debug, Deserialize)]
struct Repository {
    full_name: String,
    /// GitHub's id of the repository, which a deploy is told as `VERCEL_GIT_REPO_ID` (decision 0142).
    #[serde(default)]
    id: Option<u64>,
}

#[derive(Debug, Deserialize)]
struct HeadCommit {
    /// The commit's whole message, when GitHub said one (decision 0199).
    #[serde(default)]
    message: Option<String>,
    #[serde(default)]
    author: Option<Author>,
}

/// A commit's author as a push says it: `username` only where GitHub knows the commit's email as an account's.
#[derive(Debug, Deserialize)]
struct Author {
    #[serde(default)]
    username: Option<String>,
}

/// The installation of Weft's GitHub App a delivery came from.
#[derive(Debug, Deserialize)]
struct InstallationRef {
    id: u64,
}

#[derive(Debug, Deserialize)]
struct InstallationEvent {
    action: String,
    installation: InstallationRef,
}

/// The projects on `repo` a delivery reaches: every one for a repository's own webhook, only the linking team's
/// for one from an installation of the App, and none for an installation no team linked.
async fn reached<S: Stores>(
    state: &AppState<S>,
    repo: &str,
    installation: Option<&InstallationRef>,
) -> Result<Vec<weft_domain::Project>, Failure> {
    let projects = state.projects().of_repo(repo).await?;
    Ok(match super::github_app::team_of_delivery(state, installation.map(|i| i.id)).await? {
        None => projects,
        Some(team) => projects.into_iter().filter(|p| team.as_ref() == Some(&p.team)).collect(),
    })
}

pub(super) async fn deliver<S: Stores>(
    State(state): State<AppState<S>>,
    headers: HeaderMap,
    body: Bytes,
) -> Result<(StatusCode, Json<Value>), Failure> {
    let Some(auth) = &state.github_webhook else {
        return Err(Failure::new(
            ErrorCode::NotFound,
            "GitHub webhooks are not enabled here: set WEFT_GITHUB_WEBHOOK_SECRET",
        ));
    };
    let signature = headers
        .get("x-hub-signature-256")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("sha256="))
        .and_then(hex);
    if !signature.is_some_and(|tag| auth.verify(&body, &tag)) {
        return Err(Failure::new(
            ErrorCode::Unauthorized,
            "the delivery is not signed with this webhook's secret",
        ));
    }
    match headers.get("x-github-event").and_then(|v| v.to_str().ok()) {
        Some("ping") => Ok((StatusCode::OK, Json(json!({ "pong": true })))),
        Some("push") => push(&state, &body).await,
        Some("pull_request") => pull_request(&state, &body).await,
        Some("installation") => installation(&state, &body).await,
        other => Ok((StatusCode::ACCEPTED, Json(json!({ "ignored": other.unwrap_or("an unnamed event") })))),
    }
}

async fn push<S: Stores>(state: &AppState<S>, body: &[u8]) -> Result<(StatusCode, Json<Value>), Failure> {
    let push: Push = serde_json::from_slice(body)
        .map_err(|e| Failure::new(ErrorCode::InvalidInput, format!("not a push GitHub sends: {e}")))?;
    // Tags and deleted branches build nothing, and are answered alike.
    let ignored = || (StatusCode::ACCEPTED, Json(json!({ "deployments": [], "ignored": push.reference })));
    let Some(branch) = push.reference.strip_prefix("refs/heads/") else { return Ok(ignored()) };
    let projects = reached(state, &push.repository.full_name, push.installation.as_ref()).await?;
    if push.deleted {
        github_deleted::deleted(state, &projects, branch).await?;
        return Ok(ignored());
    }
    // Before anything else is decided about it, also where it builds nothing.
    github_deleted::pushed(state, &projects, branch).await?;
    let (mut started, mut held, mut skipped) = (Vec::new(), Vec::new(), Vec::new());
    // What GitHub says of the push and git does not, for the deploy to be told (decision 0142).
    let login = push.head_commit.as_ref().and_then(|c| c.author.as_ref()).and_then(|a| a.username.as_deref());
    let pull = if projects.is_empty() { None } else { state.open_pull_request(&projects, branch).await };
    let said = weft_domain::GitHubIds::new(push.repository.id, login, pull);
    for project in projects {
        // A project taken down builds nothing (decision 0089).
        if let Some(why) = weft_application::takedown_refusal(&*state.reports, &project).await? {
            held.push(json!({ "project": project.name.to_string(), "waits": why }));
            continue;
        }
        // Stopped, auto-deploy off, or branch previews off for another branch: builds nothing (2xx; activity notes).
        if let Some(why) = project.push_skip_reason(branch) {
            skipped.push(skip(state, &project, branch, &why).await?);
            continue;
        }
        // A team whose first app is live builds a push only on the plan (decision 0087).
        if let Some(why) = state.held_push(&project, branch).await? {
            held.push(json!({ "project": project.name.to_string(), "waits": why.to_string() }));
            continue;
        }
        let message = push.head_commit.as_ref().and_then(|c| c.message.as_deref());
        let deployed = state.builds().deploy_push(&project, branch, &push.after, said.clone(), message).await;
        // One project's queue being full is no reason to leave out the others the push reaches.
        if let Err(BuildError::Queue(full @ JobQueueError::Full(_))) = &deployed {
            skipped.push(skip(state, &project, branch, &full.to_string()).await?);
            continue;
        }
        if let Some((revision, _)) = deployed? {
            // Its build is queued: the team's held claims look again (decision 0043).
            state.changes.announce(Some(&project.team)).await;
            state.tell_pull_requests(&project.id, branch);
            started
                .push(json!({ "project": project.name.to_string(), "deployment": revision.id.to_string() }));
        }
    }
    Ok((
        StatusCode::ACCEPTED,
        Json(match (held.is_empty(), skipped.is_empty()) {
            (true, true) => json!({ "deployments": started }),
            (false, true) => json!({ "deployments": started, "held": held }),
            (true, false) => json!({ "deployments": started, "skipped": skipped }),
            (false, false) => json!({ "deployments": started, "held": held, "skipped": skipped }),
        }),
    ))
}

/// A push that builds nothing, written in the team's activity with why, as the answer to GitHub says it.
async fn skip<S: Stores>(
    state: &AppState<S>,
    project: &weft_domain::Project,
    branch: &str,
    why: &str,
) -> Result<Value, Failure> {
    let entry = weft_domain::Activity {
        team: project.team.clone(),
        at: state.clock.now(),
        by: "github".to_owned(),
        what: format!("skipped a push to {branch} of {}", project.name),
        why: why.to_owned(),
        done: true,
    };
    // ast-grep-ignore: entry-written-apart -- a push that was skipped: nothing is saved.
    state.activity.record(entry).await.map_err(|e| {
        Failure::new(ErrorCode::Unavailable, format!("could not record the skipped push: {e}"))
    })?;
    Ok(json!({ "project": project.name.to_string(), "reason": why }))
}

#[derive(Debug, Deserialize)]
struct PullRequestEvent {
    action: String,
    pull_request: PullRequestHead,
    repository: Repository,
    #[serde(default)]
    installation: Option<InstallationRef>,
}

#[derive(Debug, Deserialize)]
struct PullRequestHead {
    head: Head,
}

#[derive(Debug, Deserialize)]
struct Head {
    #[serde(rename = "ref")]
    branch: String,
    repo: Option<Repository>,
}

/// A pull request opened, reopened, made ready or pushed to gets its preview's comment (decision 0032). One
/// from a fork gets none: a fork's pushes deploy nothing here.
async fn pull_request<S: Stores>(
    state: &AppState<S>,
    body: &[u8],
) -> Result<(StatusCode, Json<Value>), Failure> {
    let event: PullRequestEvent = serde_json::from_slice(body).map_err(|e| {
        Failure::new(ErrorCode::InvalidInput, format!("not a pull request event GitHub sends: {e}"))
    })?;
    let repo = &event.repository.full_name;
    let same_repo =
        event.pull_request.head.repo.as_ref().is_some_and(|head| head.full_name.eq_ignore_ascii_case(repo));
    let wanted = matches!(event.action.as_str(), "opened" | "reopened" | "synchronize" | "ready_for_review");
    if !same_repo || !wanted {
        return Ok((StatusCode::ACCEPTED, Json(json!({ "commented": [], "ignored": event.action }))));
    }
    let branch = &event.pull_request.head.branch;
    let mut told = Vec::new();
    let mut skipped = Vec::new();
    for project in reached(state, repo, event.installation.as_ref()).await? {
        if let Some(why) = project.push_skip_reason(branch) {
            skipped.push(json!({
                "project": project.name.to_string(),
                "reason": why,
            }));
            continue;
        }
        state.tell_pull_requests(&project.id, branch);
        told.push(project.name.to_string());
    }
    Ok((
        StatusCode::ACCEPTED,
        Json(if skipped.is_empty() {
            json!({ "commented": told })
        } else {
            json!({ "commented": told, "skipped": skipped })
        }),
    ))
}

/// The App uninstalled on GitHub: its installation is no team's any more.
async fn installation<S: Stores>(
    state: &AppState<S>,
    body: &[u8],
) -> Result<(StatusCode, Json<Value>), Failure> {
    let event: InstallationEvent = serde_json::from_slice(body).map_err(|e| {
        Failure::new(ErrorCode::InvalidInput, format!("not an installation event GitHub sends: {e}"))
    })?;
    if event.action != "deleted" {
        return Ok((StatusCode::ACCEPTED, Json(json!({ "ignored": event.action }))));
    }
    let unlinked = super::github_app::uninstalled(state, event.installation.id).await?;
    Ok((StatusCode::ACCEPTED, Json(json!({ "unlinked": unlinked }))))
}

/// Lowercase or uppercase hexadecimal to bytes; `None` for anything else.
pub(super) fn hex(text: &str) -> Option<Vec<u8>> {
    if !text.len().is_multiple_of(2) {
        return None;
    }
    (0..text.len())
        .step_by(2)
        .map(|i| text.get(i..i + 2).and_then(|pair| u8::from_str_radix(pair, 16).ok()))
        .collect()
}

#[cfg(test)]
#[path = "github_tests.rs"]
mod tests;
