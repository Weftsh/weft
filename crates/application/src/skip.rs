//! The deploys a project's own rules skip (decision 0068). Only a deploy a push started looks at them: its
//! branch's deploys turned off by `git.deploymentEnabled`, or its `ignoreCommand` exiting 0. A deploy someone
//! asked for builds whatever they say.

use std::path::{Path, PathBuf};

use weft_domain::DeploySpec;
use weft_ports::{CommandRunner, CommandSpec, Fetched};

use crate::server_build::BuildRequest;

/// Why the project's own rules skip this deploy, if they do. `env` is what the build's commands get, `dir` the
/// project's folder in the checkout, `commit` the commit fetched, and `toolchain` the folders of the runtime the
/// build runs on.
pub(crate) fn skipped_by(
    request: &BuildRequest<'_>,
    runner: &dyn CommandRunner,
    spec: &DeploySpec,
    dir: &Path,
    env: &[(String, String)],
    fetched: Option<&Fetched>,
    toolchain: &[PathBuf],
) -> Option<String> {
    if !request.pushed {
        return None;
    }
    let file = spec.source.file();
    if !spec.deploys_branch(request.branch) {
        return Some(format!("{file}'s git.deploymentEnabled turns off deploys of `{}`", request.branch));
    }
    let command = spec.branches.ignore_command.as_deref()?;
    let ours = vercel_env(request, fetched, spec);
    let mut env: Vec<(String, String)> =
        env.iter().filter(|(key, _)| !ours.iter().any(|(set, _)| set == key)).cloned().collect();
    env.extend(ours);
    let run = CommandSpec {
        command,
        dir,
        checkout: request.workdir,
        env: &env,
        timeout: request.timeout,
        output: request.log,
        wrapper: None,
        home: None,
        image_root: None,
        system_root: None,
        toolchain,
        programs: &[],
        reach: &[],
        services: None,
    };
    // Anything but exit 0 builds it, as on Vercel: another code, a signal, its time limit, or a command that
    // could not start, which the build's own commands then meet.
    let skips = runner.run(&run).is_ok_and(|outcome| outcome.succeeded);
    skips.then(|| format!("`{command}` exited 0: {file}'s ignoreCommand skips this deploy"))
}

/// The variables Vercel gives its Ignored Build Step, which the scripts people write read, the commit the branch last
/// went live with among them (`turbo-ignore` compares with it); and git, told to trust the checkout whoever owns it,
/// so `git diff HEAD^ HEAD` works in a container.
fn vercel_env(
    request: &BuildRequest<'_>,
    fetched: Option<&Fetched>,
    spec: &DeploySpec,
) -> Vec<(String, String)> {
    let mut vars = crate::build_env::vercel(request, fetched, spec);
    if let Some(previous) = request.deployment.previous {
        vars.push(("VERCEL_GIT_PREVIOUS_SHA".to_owned(), previous.to_owned()));
    }
    let git =
        [("GIT_CONFIG_COUNT", "1"), ("GIT_CONFIG_KEY_0", "safe.directory"), ("GIT_CONFIG_VALUE_0", "*")];
    vars.extend(git.into_iter().map(|(key, value)| (key.to_owned(), value.to_owned())));
    vars
}
