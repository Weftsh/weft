//! `weft app-key` (decision 0187): how a project's production key (`WEFT_TOKEN`) stands, and the key rotated alone
//! when it leaked: the old one is refused from the answer on, and production is deployed again with the new one.

use clap::{Args, Subcommand};
use weft_contracts::{ApiError, AppKeyRotated, AppKeyView};

use crate::Done;
use crate::client::{Client, segment};

/// `weft app-key`: shows how production's key stands, or rotates it.
#[derive(Debug, Args)]
pub struct AppKeyArgs {
    #[command(subcommand)]
    pub command: AppKeyCommand,
}

#[derive(Debug, Clone, Subcommand)]
pub enum AppKeyCommand {
    /// How a project's production key (WEFT_TOKEN) stands: when it was last rotated, by whom, and whether
    /// production holds the key now in use (never the key itself)
    Show {
        /// The project's name
        project: String,
    },
    /// Rotate a project's production key (WEFT_TOKEN) when it leaked: the old key is refused from now on, and
    /// production is deployed again so its app is given the new one; jobs already queued are still delivered
    Rotate {
        /// The project's name
        project: String,
    },
}

/// What `weft app-key` did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum AppKeyDone {
    Shown(AppKeyView),
    Rotated(AppKeyRotated),
}

pub(crate) fn execute(client: &Client, command: AppKeyCommand) -> Result<Done, ApiError> {
    let path = |project: &str| format!("/v1/projects/{}/app-key", segment(project));
    let done = match command {
        AppKeyCommand::Show { project } => AppKeyDone::Shown(client.get(&path(&project))?),
        AppKeyCommand::Rotate { project } => {
            AppKeyDone::Rotated(client.post(&format!("{}/rotate", path(&project)), &serde_json::json!({}))?)
        }
    };
    Ok(Done::AppKey(done))
}

pub(crate) fn json(done: &AppKeyDone) -> serde_json::Result<String> {
    match done {
        AppKeyDone::Shown(view) => serde_json::to_string_pretty(view),
        AppKeyDone::Rotated(rotated) => serde_json::to_string_pretty(rotated),
    }
}

pub(crate) fn text(done: &AppKeyDone, now_ms: u64) -> String {
    match done {
        AppKeyDone::Shown(view) => shown(view, now_ms),
        AppKeyDone::Rotated(rotated) => rotated_text(rotated),
    }
}

/// `shop's production key (WEFT_TOKEN) was rotated by octocat 2m ago. Production holds the key now in use.`
fn shown(view: &AppKeyView, now_ms: u64) -> String {
    let project = &view.project;
    let rotated = match (&view.rotated_by, view.rotated_at) {
        (Some(by), Some(at)) => {
            let ago = crate::agents::ago(now_ms.saturating_sub(at) / 1000);
            format!("{project}'s production key (WEFT_TOKEN) was rotated by {by} {ago}")
        }
        _ => format!("{project}'s production key (WEFT_TOKEN) was never rotated"),
    };
    let holds = match view.production_holds_it {
        Some(true) => "Production holds the key now in use.".to_owned(),
        // Nothing was rotated, so it is no older key of production's: a preview's, promoted before decision 0248.
        Some(false) if view.rotations == 0 => format!(
            "Production serves a deployment made as a preview, which holds the previews' key: its app refuses its \
             background jobs, queues none and keeps no blob until it is built as production's (`weft promote \
             {project} <id>` with its id)."
        ),
        Some(false) => format!(
            "Production holds a key rotated since, which is refused: its app queues no job and keeps no blob until \
             production is deployed again (`weft deploy {project}`)."
        ),
        None => "Production serves nothing yet: its first deploy is given the key now in use.".to_owned(),
    };
    format!("{rotated}. {holds}")
}

fn rotated_text(rotated: &AppKeyRotated) -> String {
    let project = &rotated.key.project;
    let mut lines = vec![format!(
        "{project}'s production key (WEFT_TOKEN) was rotated: the old key is refused from now on. Jobs already \
         queued are still delivered."
    )];
    for redeploy in &rotated.redeploys {
        let deployment = redeploy.deployment.as_deref().unwrap_or("a deployment");
        lines.push(format!(
            "Deploying production again ({deployment}, {} at {}) so its app is given the new key: {}",
            redeploy.branch, redeploy.commit, redeploy.url
        ));
    }
    lines.extend(rotated.kept.iter().cloned());
    if rotated.redeploys.is_empty() {
        lines.push(format!(
            "Until production is deployed again (`weft deploy {project}`), its app's key is refused."
        ));
    }
    lines.join("\n")
}

#[cfg(test)]
#[path = "app_key_tests.rs"]
mod tests;
