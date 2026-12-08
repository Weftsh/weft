//! What a repository asks of its runtime (decision 0090): the Node `engines.node` names, else `.nvmrc`, else
//! `.node-version`, and its package manager as detection chose it, at the version the `packageManager` it was read
//! from names (the app's own, or its workspace's).

use weft_domain::{ConfigKind, ConfigWarning, ManagerAsk, ManagerTool, NodeAsk, ToolchainAsk};
use weft_ports::RepoFiles;

use crate::manager::Manager;
use crate::package::Package;

/// The ask, and a warning for a version nobody could read (the newest LTS release is used then). `manager` is the
/// one detection chose, with the `packageManager` it was read from, if any.
pub(crate) fn ask(
    package: &Package,
    manager: (Manager, Option<&str>),
    files: &dyn RepoFiles,
) -> (ToolchainAsk, Option<ConfigWarning>) {
    let written = package.node.clone().map(|text| (text, "engines.node")).or_else(|| {
        [".nvmrc", ".node-version"].into_iter().find_map(|file| {
            let bytes = files.read(file)?;
            let text = String::from_utf8_lossy(&bytes).into_owned();
            first_line(&text).map(|line| (line.to_owned(), file))
        })
    });
    let mut warning = None;
    let node = written.and_then(|(text, from)| match NodeAsk::parse(&text, from) {
        Ok(ask) => Some(ask),
        Err(error) => {
            let file = if from == "engines.node" { ConfigKind::Detected.file() } else { from };
            let message = format!("{error}, so the newest LTS release of Node is used");
            warning = Some(ConfigWarning { file: file.to_owned(), key: from.to_owned(), message });
            None
        }
    });
    (ToolchainAsk { node, manager: manager_ask(manager) }, warning)
}

/// The package manager to fetch: none for npm, which comes with Node.
fn manager_ask((manager, named): (Manager, Option<&str>)) -> Option<ManagerAsk> {
    let tool = match manager {
        Manager::Npm => return None,
        Manager::Pnpm => ManagerTool::Pnpm,
        Manager::Yarn => ManagerTool::Yarn,
        Manager::Bun => ManagerTool::Bun,
    };
    let named = named.and_then(ManagerAsk::from_package_manager);
    // Yarn 2 and later only when `packageManager` says so; a version of another tool is not this one's.
    named
        .filter(|ask| ask.tool == tool || (tool == ManagerTool::Yarn && ask.tool == ManagerTool::YarnBerry))
        .or(Some(ManagerAsk { tool, version: None, hash: None }))
}

/// The first line of a `.nvmrc` that says something: not blank, not a comment.
fn first_line(text: &str) -> Option<&str> {
    text.lines().map(|line| line.split('#').next().unwrap_or_default().trim()).find(|line| !line.is_empty())
}
