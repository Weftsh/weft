//! `weft networks` (decision 0167): a team's private networks, whose projects reach each other at
//! `http://<project>.internal` and nothing else does that way. `--json` gives what the API answers.

use weft_contracts::{
    AddToNetwork, ApiError, CreateNetwork, NetworkDeleted, NetworkView, PreviewsReachProduction,
};

use crate::Done;
use crate::args::NetworksCommand;
use crate::client::{Client, segment};

/// What `weft networks` did.
#[derive(Debug)]
pub(crate) enum NetworksDone {
    Listed(Vec<NetworkView>),
    Shown(NetworkView),
    Created(NetworkView),
    Deleted(NetworkDeleted),
    /// A network as a change left it, and what the change did, in words.
    Changed(NetworkView, String),
}

pub(crate) fn execute(client: &Client, command: NetworksCommand) -> Result<Done, ApiError> {
    let path = |network: &str, rest: &str| format!("/v1/networks/{}{rest}", segment(network));
    let done = match command {
        NetworksCommand::List => NetworksDone::Listed(client.get("/v1/networks")?),
        NetworksCommand::Show { network } => NetworksDone::Shown(client.get(&path(&network, ""))?),
        NetworksCommand::Create { name } => {
            NetworksDone::Created(client.post("/v1/networks", &CreateNetwork { name })?)
        }
        NetworksCommand::Delete { network } => NetworksDone::Deleted(client.delete(&path(&network, ""))?),
        NetworksCommand::Add { network, project } => {
            let mut view = None;
            for (nth, project) in project.into_iter().enumerate() {
                let body = AddToNetwork { project };
                // Adding is the same however often it is done: only the first carries the command's key.
                view = Some(if nth == 0 {
                    client.post(&path(&network, "/projects"), &body)?
                } else {
                    client.post_without_key(&path(&network, "/projects"), &body)?
                });
            }
            let view: NetworkView = view.ok_or_else(|| {
                ApiError::new(weft_contracts::ErrorCode::InvalidInput, "name at least one project")
            })?;
            let said = holds(&view);
            NetworksDone::Changed(view, said)
        }
        NetworksCommand::Remove { network, project } => {
            let view: NetworkView =
                client.delete(&path(&network, &format!("/projects/{}", segment(&project))))?;
            let said = format!("{project} is out of {}. {}", view.name, holds(&view));
            NetworksDone::Changed(view, said)
        }
        NetworksCommand::PreviewsReachProduction { network, state } => {
            let view: NetworkView = client
                .put(&path(&network, "/previews-reach-production"), &PreviewsReachProduction { state })?;
            let said = previews(&view).to_owned();
            NetworksDone::Changed(view, said)
        }
    };
    Ok(Done::Networks(done))
}

pub(crate) fn json(done: &NetworksDone) -> serde_json::Result<String> {
    match done {
        NetworksDone::Listed(list) => serde_json::to_string_pretty(list),
        NetworksDone::Shown(view) | NetworksDone::Created(view) | NetworksDone::Changed(view, _) => {
            serde_json::to_string_pretty(view)
        }
        NetworksDone::Deleted(deleted) => serde_json::to_string_pretty(deleted),
    }
}

pub(crate) fn text(done: &NetworksDone) -> String {
    match done {
        NetworksDone::Listed(list) if list.is_empty() => {
            "No networks: every project reaches no other. Make one with `weft networks create <name>`."
                .to_owned()
        }
        NetworksDone::Listed(list) => {
            let width = list.iter().map(|view| view.name.len()).max().unwrap_or(0);
            let line = |view: &NetworkView| format!("{:<width$}  {}", view.name, names(view));
            list.iter().map(line).collect::<Vec<_>>().join("\n")
        }
        NetworksDone::Shown(view) => format!("{}\n{}", holds(view), previews(view)),
        NetworksDone::Created(view) => format!(
            "Created the network {0}. Add projects with `weft networks add {0} <project>...`.",
            view.name
        ),
        NetworksDone::Deleted(gone) if gone.deleted => {
            format!("Deleted the network {}: its projects no longer reach each other.", gone.network)
        }
        NetworksDone::Deleted(gone) => format!("The team has no network named {}.", gone.network),
        NetworksDone::Changed(_, said) => format!("{said} Servers apply it within seconds."),
    }
}

/// The projects, as a list reads them: `api, web`, or `no projects`.
fn names(view: &NetworkView) -> String {
    if view.projects.is_empty() { "no projects".to_owned() } else { view.projects.join(", ") }
}

/// What the network holds, in words.
fn holds(view: &NetworkView) -> String {
    match view.projects.as_slice() {
        [] => format!("{} holds no projects.", view.name),
        [one] => format!("{} holds {one} alone: add another for it to reach.", view.name),
        [rest @ .., last] => format!(
            "{} holds {} and {last}: each reaches the others at http://<project>.internal.",
            view.name,
            rest.join(", ")
        ),
    }
}

fn previews(view: &NetworkView) -> &'static str {
    if view.previews_reach_production {
        "Previews reach the same branch's previews, and production where a project has none."
    } else {
        "Previews reach only the same branch's previews."
    }
}
