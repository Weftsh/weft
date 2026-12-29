//! The commands that Weft tells a person to deploy a project with, all written here. `weft deploy <project>` deploys the
//! newest commit of the production branch: where production serves a folder's deploy or a promoted preview, that is other
//! code, and following such a line would replace the app. So a command is named by what production serves, and the rule
//! `deploy-command-in-words` refuses one written anywhere else.

use weft_contracts::DeploymentView;
use weft_domain::sh_quoted;

use crate::client::{Client, segment};

/// What production serves of a project, as its deployments say it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Production {
    /// Nothing yet: its [`first_deploy`] takes the place of nothing.
    Nothing,
    /// A deployment, with the commands that deploy it again ([`deploy_again`]).
    Serves(String),
    /// Not known, so no command is safe to name.
    Unread,
}

impl Production {
    /// Asks for `project`'s deployments. A read that fails fails nothing: what the command was run for is done already.
    pub(crate) fn read(client: &Client, project: &str, production_branch: &str) -> Self {
        let path = format!("/v1/projects/{}/deployments", segment(project));
        let Ok(list) = client.get::<Vec<DeploymentView>>(&path) else { return Self::Unread };
        let Some(serves) = list.iter().find(|d| d.production) else { return Self::Nothing };
        deploy_again(project, production_branch, serves).map_or(Self::Unread, Self::Serves)
    }
}

/// The command that deploys a project whose production serves nothing yet.
pub(crate) fn first_deploy(project: &str) -> String {
    format!("weft deploy {project}")
}

/// The commands, between backticks, that deploy again what `d` runs. None is named that would put other code in
/// production's place: a deploy of the production branch is, under what production serves of that branch, and nowhere
/// else.
pub(crate) fn deploy_again(project: &str, production_branch: &str, d: &DeploymentView) -> Option<String> {
    let branch = sh_quoted(&d.branch);
    let of_production_branch = d.branch == production_branch;
    // Only a folder's deploy has no commit.
    match (d.production, &d.commit) {
        (true, None) => Some(format!("`weft deploy {project} --folder <folder>`")),
        (true, Some(_)) if of_production_branch => Some(format!("`weft deploy {project}`")),
        // A promoted preview, or a branch that was the production branch: a deploy of it is a preview, to promote. By
        // its commit, as the branch may have moved on since, or be gone.
        (true, Some(commit)) => Some(format!(
            "`weft deploy {project} --branch {branch} --commit {commit}` and, once that is ready, `weft promote \
             {project} <its id>`"
        )),
        // A build that production has left, or a preview of what is the production branch now: a deploy of either
        // would take the place of what production serves.
        (false, _) if d.runs_as_production || of_production_branch => None,
        (false, Some(_)) => Some(format!("`weft deploy {project} --branch {branch}`")),
        (false, None) => Some(format!("`weft deploy {project} --branch {branch} --folder <folder>`")),
    }
}

#[cfg(test)]
#[path = "deploy_words_tests.rs"]
pub(crate) mod tests;
