//! `weft app-key` (decision 0187): how a project's production key (`WEFT_TOKEN`) stands, and the key rotated alone
//! when it leaked: the old one is refused from the answer on, and production is deployed again with the new one.

use clap::{Args, Subcommand};
use weft_contracts::{ApiError, AppKeyRotated, AppKeyView, ProjectView};

use crate::Done;
use crate::client::{Client, segment};
use crate::deploy_words::Production;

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

/// What `weft app-key` did, and what production serves where the words say to deploy it again.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum AppKeyDone {
    Shown(AppKeyView, Production),
    Rotated(AppKeyRotated, Production),
}

/// `json` prints the API's answer alone, so nothing more is asked for its words.
pub(crate) fn execute(client: &Client, command: AppKeyCommand, json: bool) -> Result<Done, ApiError> {
    let path = |project: &str| format!("/v1/projects/{}/app-key", segment(project));
    let done = match command {
        AppKeyCommand::Show { project } => {
            let view: AppKeyView = client.get(&path(&project))?;
            let production = production(client, &project, !json && holds_a_refused_key(&view));
            AppKeyDone::Shown(view, production)
        }
        AppKeyCommand::Rotate { project } => {
            let rotated: AppKeyRotated =
                client.post(&format!("{}/rotate", path(&project)), &serde_json::json!({}))?;
            let production = production(client, &project, !json && stays_refused(&rotated));
            AppKeyDone::Rotated(rotated, production)
        }
    };
    Ok(Done::AppKey(done))
}

/// Whether [`shown`] says to deploy production again.
fn holds_a_refused_key(view: &AppKeyView) -> bool {
    view.production_holds_it == Some(false) && view.production_serves_preview.is_none()
}

/// Whether [`rotated_text`] says to: production that serves nothing has no app whose key is refused.
fn stays_refused(rotated: &AppKeyRotated) -> bool {
    rotated.redeploys.is_empty() && rotated.key.production_holds_it == Some(false)
}

/// What production serves, read only where the words need it.
fn production(client: &Client, project: &str, needed: bool) -> Production {
    if !needed {
        return Production::Unread;
    }
    match client.get::<ProjectView>(&format!("/v1/projects/{}", segment(project))) {
        Ok(view) => Production::read(client, project, &view.production_branch),
        Err(_) => Production::Unread,
    }
}

/// " (`weft deploy shop`)" after "deployed again", by what production serves; nothing where that is not known.
fn by(production: &Production) -> String {
    match production {
        Production::Serves(again) => format!(" ({again})"),
        Production::Nothing | Production::Unread => String::new(),
    }
}

pub(crate) fn json(done: &AppKeyDone) -> serde_json::Result<String> {
    match done {
        AppKeyDone::Shown(view, _) => serde_json::to_string_pretty(view),
        AppKeyDone::Rotated(rotated, _) => serde_json::to_string_pretty(rotated),
    }
}

pub(crate) fn text(done: &AppKeyDone, now_ms: u64) -> String {
    match done {
        AppKeyDone::Shown(view, production) => shown(view, production, now_ms),
        AppKeyDone::Rotated(rotated, production) => rotated_text(rotated, production),
    }
}

/// `shop's production key (WEFT_TOKEN) was rotated by octocat 2m ago. Production holds the key now in use.`
fn shown(view: &AppKeyView, production: &Production, now_ms: u64) -> String {
    let project = &view.project;
    let rotated = match (&view.rotated_by, view.rotated_at) {
        (Some(by), Some(at)) => {
            let ago = crate::agents::ago(now_ms.saturating_sub(at) / 1000);
            format!("{project}'s production key (WEFT_TOKEN) was rotated by {by} {ago}")
        }
        _ => format!("{project}'s production key (WEFT_TOKEN) was never rotated"),
    };
    let holds = match (view.production_holds_it, &view.production_serves_preview) {
        (_, Some(preview)) => format!(
            "Production serves {preview}, made as a preview, which holds the previews' key: its app refuses its \
             background jobs, queues none and keeps no blob until it is built as production's (`weft promote \
             {project} {preview}`)."
        ),
        (Some(true), None) => "Production holds the key now in use.".to_owned(),
        (Some(false), None) => format!(
            "Production holds a key rotated since, which is refused: its app queues no job and keeps no blob until \
             production is deployed again{}.",
            by(production)
        ),
        (None, None) => {
            "Production serves nothing yet: its first deploy is given the key now in use.".to_owned()
        }
    };
    format!("{rotated}. {holds}")
}

fn rotated_text(rotated: &AppKeyRotated, production: &Production) -> String {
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
    if stays_refused(rotated) {
        lines
            .push(format!("Until production is deployed again{}, its app's key is refused.", by(production)));
    }
    lines.join("\n")
}

#[cfg(test)]
#[path = "app_key_tests.rs"]
mod tests;
