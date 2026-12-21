//! What a repository asks of its runtime (decision 0090): the Node `engines.node` names, else `.nvmrc`, else
//! `.node-version`, and its package manager as detection chose it, at the version the `packageManager` it was read
//! from names (the app's own, or its workspace's).

use weft_domain::{
    ConfigKind, ConfigWarning, ManagerAsk, ManagerTool, NodeAsk, ToolchainAsk, bun_major, pnpm_for_lockfile,
};
use weft_ports::RepoFiles;

use crate::manager::{Found, Manager};
use crate::package::Package;

/// The ask, and a warning for a version nobody could read (Node 22 LTS is used then). `manager` is what detection
/// found. Precedence when a project sets no override: `engines.node`, else `.nvmrc`, else `.node-version`, else
/// Node 22 LTS.
pub(crate) fn ask(
    package: &Package,
    manager: &Found,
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
            let message = format!("{error}, so Node 22 LTS is used");
            warning = Some(ConfigWarning { file: file.to_owned(), key: from.to_owned(), message });
            None
        }
    });
    (ToolchainAsk { node, manager: manager_ask(manager), bun: None, program: None }, warning)
}

/// The Bun `engines.bun` asks to run on (decision 0134), and a warning for a version Weft cannot run, which runs the
/// app on Node, as Vercel refuses to build it.
pub(crate) fn bun(package: &Package) -> (Option<u64>, Option<ConfigWarning>) {
    match package.bun.as_deref().map(bun_major) {
        None => (None, None),
        Some(Ok(major)) => (Some(major), None),
        Some(Err(error)) => {
            let message = format!("{error}, so the app runs on Node");
            let file = crate::package::FILE.to_owned();
            (None, Some(ConfigWarning { file, key: "engines.bun".to_owned(), message }))
        }
    }
}

/// The package manager to fetch: none for npm, which comes with Node. At the version `packageManager` names, else, for
/// pnpm, the newest release of the major its lockfile's version asks for (as Vercel chooses it), else its latest.
fn manager_ask(found: &Found) -> Option<ManagerAsk> {
    let tool = match found.manager {
        Manager::Npm => return None,
        Manager::Pnpm => ManagerTool::Pnpm,
        Manager::Yarn => ManagerTool::Yarn,
        Manager::Bun => ManagerTool::Bun,
    };
    let named = found.named.as_deref().and_then(ManagerAsk::from_package_manager);
    let locked = found.lockfile.as_deref().and_then(pnpm_for_lockfile).filter(|_| tool == ManagerTool::Pnpm);
    // Yarn 2 and later only when `packageManager` says so; a version of another tool is not this one's.
    named
        .filter(|ask| ask.tool == tool || (tool == ManagerTool::Yarn && ask.tool == ManagerTool::YarnBerry))
        .or_else(|| Some(locked.map_or(ManagerAsk::latest(tool), |major| ManagerAsk::newest_of(tool, major))))
}

/// The first line of a `.nvmrc` that says something: not blank, not a comment.
fn first_line(text: &str) -> Option<&str> {
    text.lines().map(|line| line.split('#').next().unwrap_or_default().trim()).find(|line| !line.is_empty())
}
