//! Where in its checkout a project is built and served from. A repository can commit its root directory as a link, and
//! a build can leave its output directory as one. A link that stays in the checkout is followed, as git and the build
//! follow it; one that leads out of it, to another project's build or the agent's own folder, would have the server
//! build and serve what is not the repository's, so the build fails and says which it is.

use std::path::PathBuf;

use weft_domain::DeploySpec;
use weft_ports::RepoFiles;

use crate::server_build::{BuildRequest, BuildTools};

/// The project's directory in the checkout and its files, or why there is none to build in.
pub(crate) fn project(
    request: &BuildRequest<'_>,
    tools: &BuildTools<'_>,
) -> Result<(PathBuf, Box<dyn RepoFiles>), String> {
    let Some(root) = request.root else {
        return Ok((request.workdir.to_path_buf(), (tools.open)(request.workdir)));
    };
    let dir = request.workdir.join(root.as_str());
    let files = (tools.open)(&dir);
    if files.leads_out("") {
        return Err(out(&format!("the root directory {root}")));
    }
    if !dir.is_dir() {
        return Err(format!("the root directory {root} is not in the repository on {}", request.branch));
    }
    Ok((dir, files))
}

/// Why nothing is built from or served of what a project's commands left, if they left a link out of the checkout in
/// place of its root directory, its Dockerfile or its output directory.
pub(crate) fn led_out(files: &dyn RepoFiles, spec: &DeploySpec) -> Option<String> {
    let build = &spec.build;
    if files.leads_out("") {
        return Some(out(&format!("the root directory {}", build.root_directory.as_deref().unwrap_or("/"))));
    }
    let dockerfile = build.dockerfile.as_deref().map(|path| ("the Dockerfile", path));
    let output = build.output_directory.as_ref().map(|path| ("the output directory", path.as_str()));
    let found = dockerfile.into_iter().chain(output).find(|(_, path)| files.leads_out(path));
    found.map(|(what, path)| out(&format!("{what} {path}")))
}

/// Where in its output directory a site is, now that its build has left it there (decision 0145).
pub(crate) fn settle_output(files: &dyn RepoFiles, spec: &mut DeploySpec) {
    let build = &mut spec.build;
    if let (Some(within), Some(base)) = (build.output_within.take(), build.output_directory.as_ref()) {
        build.output_directory = Some(within.resolve(base.as_str(), |dir| files.list(dir)).into());
    }
}

fn out(what: &str) -> String {
    format!("{what} is a link that leads out of the repository: nothing outside it is built or served")
}

#[cfg(test)]
#[path = "build_place_tests.rs"]
mod tests;
