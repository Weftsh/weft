//! `weft secret-key` (decision 0176): where a change of the control plane's secret key stands, and when the key before
//! may go. The operator's alone: the control plane refuses any other token.

use clap::{Args, Subcommand};
use weft_contracts::secret_key::counted;
use weft_contracts::{ApiError, SecretKeyView};

use crate::Done;
use crate::client::Client;

/// `weft secret-key`.
#[derive(Debug, Args)]
pub struct SecretKeyArgs {
    #[command(subcommand)]
    pub command: SecretKeyCommand,
}

#[derive(Debug, Clone, Copy, Subcommand)]
pub enum SecretKeyCommand {
    /// Where a change of the secret key stands: the keys the control plane holds, and the values, servers and
    /// deployments still under the key before, until it may be removed
    Status,
}

pub(crate) fn execute(client: &Client, command: SecretKeyCommand) -> Result<Done, ApiError> {
    match command {
        SecretKeyCommand::Status => client.get("/v1/secret-key").map(Done::SecretKey),
    }
}

/// Where the change stands in words, what is still under the key before as tables, and what to do next.
pub(crate) fn text(view: &SecretKeyView) -> String {
    let key = view.key.as_deref().unwrap_or_default();
    let mut lines = match view.phase.as_str() {
        "none" => vec![
            "This control plane was started without a secret key: it keeps nothing past its own life, so there is \
             no key to change. Start it with WEFT_SECRET_KEY to keep what it holds."
                .to_owned(),
        ],
        "accepting" => accepting(view, key),
        "switched" => switched(view, key),
        _ => vec![format!(
            "Settled on the secret key {key}: no change of it is under way. To change it, start every control plane \
             with the next key in WEFT_SECRET_KEY_NEXT beside it."
        )],
    };
    let unopenable: Vec<(&str, usize)> =
        view.values.iter().map(|values| (values.kind.as_str(), values.unopenable)).collect();
    if unopenable.iter().any(|(_, count)| *count > 0) {
        lines.push(String::new());
        lines.push(format!(
            "{} sealed under no key this control plane holds (WEFT_SECRET_KEY_LOST): they stay as they are, unread. \
             Set each again where it came from.",
            counted(&unopenable)
        ));
    }
    lines.join("\n")
}

fn leaving(view: &SecretKeyView) -> String {
    let leaving: Vec<(&str, usize)> =
        view.values.iter().map(|values| (values.kind.as_str(), values.leaving)).collect();
    counted(&leaving)
}

fn accepting(view: &SecretKeyView, key: &str) -> Vec<String> {
    let next = view.next.as_deref().unwrap_or_default();
    vec![
        format!(
            "Accepting the next key {next} beside {key}, which values are still sealed and keys signed under ({} \
             now).",
            leaving(view)
        ),
        format!(
            "Once every control plane on this database accepts it, switch every control plane to it: {next}'s key in \
             WEFT_SECRET_KEY, and {key}'s in WEFT_SECRET_KEY_BEFORE."
        ),
    ]
}

fn switched(view: &SecretKeyView, key: &str) -> Vec<String> {
    let before = view.before.as_deref().unwrap_or_default();
    let mut lines =
        vec![format!("Switched to the secret key {key}. The key before, {before}, is still accepted.")];
    if view.values.iter().any(|values| values.leaving > 0) {
        lines.push(format!(
            "Still under the key before: {}, sealed again by the control plane every 30 seconds.",
            leaving(view)
        ));
    }
    if !view.servers.is_empty() {
        lines.push(String::new());
        lines.push(format!(
            "{} server(s) have not called in on a key under {key} yet, offline ones too. Each is handed one as it \
             calls:",
            view.servers.len()
        ));
        let rows: Vec<Vec<String>> =
            view.servers.iter().map(|on| vec![on.server.clone(), on.team.clone()]).collect();
        lines.push(crate::tables::columns(&["SERVER", "TEAM"], &rows));
    }
    if !view.deployments.is_empty() {
        lines.push(String::new());
        lines.push(format!(
            "{} deployment(s) in service were given their app's key under the key before. Deploy each again, or it \
             loses Weft's API and its jobs once that key goes:",
            view.deployments.len()
        ));
        let rows: Vec<Vec<String>> = view
            .deployments
            .iter()
            .map(|on| vec![on.team.clone(), on.project.clone(), on.revision.clone()])
            .collect();
        lines.push(crate::tables::columns(&["TEAM", "PROJECT", "REVISION"], &rows));
    }
    lines.push(String::new());
    lines.push(if view.may_end {
        "Nothing is left under the key before: remove WEFT_SECRET_KEY_BEFORE from every control plane, and start \
         each again."
            .to_owned()
    } else {
        "Something is still under the key before: leave WEFT_SECRET_KEY_BEFORE set until this says nothing is."
            .to_owned()
    });
    lines
}
