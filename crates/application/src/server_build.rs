//! What an agent does with a build job, on the customer's server: fetch the code, read its deploy
//! configuration (whatever host it was written for), run its install and build commands, then its release
//! command (a Procfile's `release:`, such as migrations): a revision takes traffic only if that succeeds. A
//! deploy a push started is skipped first if the project's own rules say so (decision 0068). Every command has
//! the project's build cache's home, and the framework's cache is put back first and kept once all succeed
//! (decision 0079). A repository with a `package.json` builds on the runtime it asks for, which the server provides
//! (decision 0090). Its functions in `api/` are found before it builds, as Vercel finds them (decision 0135). Its
//! commands see the variables Vercel gives its builds, the project's own winning over them (decision 0138). A site whose
//! preset names a system (Ruby's, for Jekyll and Middleman) runs its commands on it, which the server prepares (decision
//! 0158).

use std::collections::BTreeMap;
use std::path::Path;
use std::time::Duration;

use weft_domain::{
    BuildHook, CommitNote, ConfigKind, DeploySpec, DeployUrls, GitHubIds, ProgramAsk, ProjectBuild,
    RelatedProject, RepoRef, RepoToken, RootDirectory, Toolchain, ToolchainAsk,
};
use weft_ports::{
    BuildCache, CommandRunner, ConfigSource, Fetched, FrameworkDetector, ImageBuilder, Provided, RepoFiles,
    Source, Toolchains,
};

use crate::deploy_config::resolve_deploy;
use crate::release_command::ReleaseCommand;
use crate::skip::skipped_by;

#[derive(Debug, Clone, Copy)]
pub struct BuildRequest<'a> {
    pub repo: &'a RepoRef,
    pub branch: &'a str,
    pub commit: Option<&'a str>,
    /// What a private repository is read with (decision 0045).
    pub token: Option<&'a RepoToken>,
    /// An empty directory to build in.
    pub workdir: &'a Path,
    /// Where in the repository the project lives: its config is read, and its commands run, there.
    pub root: Option<&'a RootDirectory>,
    /// The time limit for each command.
    pub timeout: Duration,
    /// The project's variables for the environment this build is for. They win over the config file's own
    /// build environment.
    pub env: &'a BTreeMap<String, String>,
    /// The file each command's output is added to as it is printed: the build's log (decision 0053).
    pub log: Option<&'a Path>,
    /// Started by a push, so the project's own rules may skip it (decision 0068).
    pub pushed: bool,
    /// Production's build, or a preview's: what `VERCEL_ENV` says to an `ignoreCommand`.
    pub production: bool,
    /// Whether its release command runs: only where the deployment is first built (`crate::release_command`).
    pub release: ReleaseCommand,
    /// What the image is named on the server when the app is built from a Dockerfile (decision 0077): the same
    /// for every build of the project, so the next one finds the layers this one made.
    pub image: &'a str,
    /// The runtime this revision built on before, for a rebuild on another server (decision 0090): asked for
    /// exactly, whatever newer release the repository's ranges would choose now.
    pub toolchain: Option<&'a Toolchain>,
    /// The project's own build settings (decision 0098), which fill what its configuration leaves unset; none:
    /// the configuration and the framework's preset alone.
    pub settings: Option<&'a ProjectBuild>,
    /// Whether a Dockerfile build's one process is a worker with no HTTP PORT (decision 0206).
    pub worker_only: bool,
    /// Which deploy it is and where it is reached, as Vercel's variables tell its commands (decision 0139).
    pub deployment: Deployment<'a>,
}

/// A deploy as Vercel's variables name it to its build (decision 0139). The default names nothing, as for a claim
/// from a control plane from before that decision, which gives no URLs.
#[derive(Debug, Clone, Copy, Default)]
pub struct Deployment<'a> {
    /// The project's id (`VERCEL_PROJECT_ID`).
    pub project: &'a str,
    /// The revision's id (`VERCEL_DEPLOYMENT_ID`).
    pub revision: &'a str,
    /// Where it is reached.
    pub urls: Option<&'a DeployUrls>,
    /// The commit its branch last went live with, which the `ignoreCommand` alone is told (`VERCEL_GIT_PREVIOUS_SHA`).
    pub previous: Option<&'a str>,
    /// What GitHub said of it (decision 0142).
    pub github: Option<&'a GitHubIds>,
    /// The other projects of its team and repository its deploy file may name as related, and where each is reached
    /// (decision 0167): none from a control plane from before, which says nothing of them.
    pub related: Option<&'a [RelatedProject]>,
}

/// How a build went: the outcome to report, the configuration it followed (with its warnings), and the commit
/// it built, once the code was fetched.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BuildOutcome {
    pub result: Result<(), String>,
    pub spec: Option<DeploySpec>,
    pub commit: Option<String>,
    /// What that commit says of itself, which its running app is told too (decision 0141).
    pub note: Option<CommitNote>,
    /// What skipped it, when the project's own rules did: nothing was built, and `result` is `Ok`.
    pub skipped: Option<String>,
}

impl BuildOutcome {
    pub(crate) fn failed(reason: String, spec: Option<DeploySpec>) -> Self {
        Self { result: Err(reason), spec, commit: None, note: None, skipped: None }
    }

    pub(crate) fn built(spec: DeploySpec) -> Self {
        Self { result: Ok(()), spec: Some(spec), commit: None, note: None, skipped: None }
    }
}

/// Puts what a build's hook needs in the project's folder (the second argument), or says why it could not.
pub type PutHook<'a> = dyn Fn(BuildHook, &Path) -> Result<(), String> + 'a;

/// The ports a build needs. `open` reads the checkout once the code is there.
pub struct BuildTools<'a> {
    pub source: &'a dyn Source,
    pub runner: &'a dyn CommandRunner,
    pub open: &'a dyn Fn(&Path) -> Box<dyn RepoFiles>,
    pub configs: &'a [&'a dyn ConfigSource],
    pub detector: &'a dyn FrameworkDetector,
    /// What builds an image from a Dockerfile; none where the server has nothing that can (decision 0077).
    pub images: Option<&'a dyn ImageBuilder>,
    /// What the project's builds of this kind keep for the next one; none: each starts from nothing.
    pub cache: Option<&'a dyn BuildCache>,
    /// What provides the runtime a repository asks for (decision 0090); none: builds use the server's own.
    pub toolchains: Option<&'a dyn Toolchains>,
    /// Adds a line of the build's own to its log, beside its commands' output.
    pub say: &'a dyn Fn(&str),
    /// Puts what a build's hook needs in place in the project's folder, before its commands run (decision 0147); none:
    /// a build with a hook fails, saying it cannot be built here.
    pub hooks: Option<&'a PutHook<'a>>,
    /// Prepares the system a build's preset names, which its commands run on (decision 0158); none: a build that names
    /// one fails, saying this server cannot provide it.
    pub systems: Option<&'a crate::build_system::PrepareSystem<'a>>,
}

impl std::fmt::Debug for BuildTools<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("BuildTools").finish_non_exhaustive()
    }
}

pub fn run_build(request: &BuildRequest<'_>, tools: &BuildTools<'_>) -> BuildOutcome {
    if let Err(reason) = crate::build_root::known(request.root) {
        return BuildOutcome::failed(reason, None);
    }
    // Live run timeline: clone covers git fetch and folder archive unpack alike (decision 0224).
    (tools.say)("weft:progress step=clone");
    match tools.source.fetch(request.repo, request.branch, request.commit, request.token, request.workdir) {
        Ok(fetched) => {
            // A folder has no commit (`Source`), and the build reports none.
            let fetched = Some(fetched).filter(|fetched| !fetched.commit.is_empty());
            (tools.say)("weft:progress step=clone done");
            (tools.say)("weft:progress step=build");
            let outcome = build_fetched(request, tools, fetched.as_ref());
            let (commit, note) = fetched.map_or((None, None), |fetched| (Some(fetched.commit), fetched.note));
            BuildOutcome { commit, note, ..outcome }
        }
        Err(error) => BuildOutcome::failed(error.to_string(), None),
    }
}

/// The build, once the commit `fetched` (or a folder, which has none) is in the work directory.
fn build_fetched(
    request: &BuildRequest<'_>,
    tools: &BuildTools<'_>,
    fetched: Option<&Fetched>,
) -> BuildOutcome {
    let failed = BuildOutcome::failed;
    let (dir, files) = match crate::build_place::project(request, tools) {
        Ok(found) => found,
        Err(reason) => return failed(reason, None),
    };
    let none = ProjectBuild::default();
    let settings = request.settings.unwrap_or(&none);
    let spec = match resolve_deploy(tools.configs, tools.detector, &*files, settings) {
        Ok(spec) => spec,
        Err(error) => return failed(error.to_string(), None),
    };
    let nothing = spec.is_none();
    let mut spec = spec.unwrap_or_else(|| DeploySpec::empty(ConfigKind::Detected));
    spec.build.root_directory = request.root.map(ToString::to_string);
    if let Err(reason) = crate::api_functions::find_api(&*files, &mut spec) {
        return failed(reason, Some(spec));
    }
    crate::build_env::unknown_related(request, tools, &mut spec);
    if nothing && spec.web().is_none() {
        // No config file, no package.json and no function to run: the project's directory is served as it is.
        return BuildOutcome::built(spec);
    }
    let mut merged = spec.build.env.clone();
    merged.extend(request.env.iter().map(|(k, v)| (k.clone(), v.clone())));
    let env: Vec<(String, String)> = merged.into_iter().collect();
    let folders = match provide(request, tools, &spec, &env) {
        Ok(provided) => {
            spec.build.toolchain = provided.as_ref().map(|provided| provided.toolchain);
            provided.as_ref().map(Provided::folders).unwrap_or_default()
        }
        Err(reason) => return failed(reason, Some(spec)),
    };
    if let Some(reason) = skipped_by(request, tools.runner, &spec, &dir, &env, fetched, &folders) {
        return BuildOutcome { skipped: Some(reason), ..BuildOutcome::built(spec) };
    }
    if spec.build.dockerfile.is_some() {
        // Looked at again: its `ignoreCommand` ran in the checkout.
        if let Some(reason) = crate::build_place::led_out(&*(tools.open)(&dir), &spec) {
            return failed(reason, Some(spec));
        }
        let outcome = crate::image_build::build_image(request, tools.images, spec, &dir, &env);
        return mark_build_done(tools, outcome);
    }
    let commands = commands_of(&spec, request.release);
    if let Err(reason) = crate::build_hook::put(tools, &spec, &dir) {
        return failed(reason, Some(spec));
    }
    let system = match crate::build_system::prepare(tools, spec.build.system, &dir) {
        Ok(system) => system,
        Err(reason) => return failed(reason, Some(spec)),
    };
    let caches = crate::build_cache::restore(request, tools, &spec, &*(tools.open)(&dir));
    let env = crate::build_env::for_commands(request, fetched, &spec, &env);
    let ran = crate::build_commands::run(request, tools, &commands, &dir, &env, &folders, system.as_ref());
    if let Err(reason) = ran {
        return failed(reason, Some(spec));
    }
    crate::build_cache::keep(request, tools, &caches);
    // Read again: what the build wrote is there now.
    mark_build_done(tools, after_commands(tools, &dir, spec))
}

/// Emit `weft:progress step=build done` when the build succeeded (decision 0224).
fn mark_build_done(tools: &BuildTools<'_>, outcome: BuildOutcome) -> BuildOutcome {
    if outcome.result.is_ok() && outcome.skipped.is_none() {
        (tools.say)("weft:progress step=build done");
    }
    outcome
}

fn after_commands(tools: &BuildTools<'_>, dir: &Path, mut spec: DeploySpec) -> BuildOutcome {
    let failed = BuildOutcome::failed;
    let files = (tools.open)(dir);
    let output = built_output(tools, &*files, &spec);
    let output = match files.unread().map_or(output, Err) {
        Ok(output) => output,
        Err(error) => return failed(error.to_string(), Some(spec)),
    };
    let outcome = match output {
        Some(mut output) => match bun_for_output(tools, &mut output) {
            Ok(()) => BuildOutcome::built(output),
            Err(reason) => failed(reason, Some(output)),
        },
        None => {
            crate::build_place::settle_output(&*files, &mut spec);
            if spec.output.is_none() && spec.api_functions().is_none() && !spec.functions.is_empty() {
                let note = "applies to the functions a build leaves in .vercel/output; this app runs as a \
                            process, with no time limit per request";
                spec.warn(spec.source.file(), "functions", note);
            }
            BuildOutcome::built(spec)
        }
    };
    let led_out = outcome.spec.as_ref().and_then(|spec| crate::build_place::led_out(&*files, spec));
    match led_out {
        Some(reason) if outcome.result.is_ok() => failed(reason, outcome.spec),
        _ => outcome,
    }
}

/// The runtime the build runs on (decision 0090), each part said in the build's log as it is found: none for an
/// image's build, a repository that asks nothing of one, or a server that provides none. Why it could not be had.
fn provide(
    request: &BuildRequest<'_>,
    tools: &BuildTools<'_>,
    spec: &DeploySpec,
    env: &[(String, String)],
) -> Result<Option<Provided>, String> {
    let Some(toolchains) = tools.toolchains.filter(|_| spec.build.dockerfile.is_none()) else {
        return Ok(None);
    };
    let ask = match (request.toolchain, &spec.build.toolchain_ask) {
        (Some(ran), _) => ran.ask(),
        (None, ask) => match program_asked(ask.clone(), env)? {
            Some(ask) => ask,
            None => return Ok(None),
        },
    };
    let provided = toolchains.provide(&ask).map_err(|error| error.to_string())?;
    say_parts(tools, &provided);
    Ok(Some(provided))
}

/// Each part of a runtime, said in the build's log as it is found.
fn say_parts(tools: &BuildTools<'_>, provided: &Provided) {
    for part in &provided.parts {
        match &part.fetched_from {
            Some(host) => (tools.say)(&format!("{}, fetched from {host}", part.name)),
            None => (tools.say)(&format!("{}, kept on this server", part.name)),
        }
    }
}

/// The install, build and release commands (the last only in a first build), each with whether it finds the
/// dependencies' programs first on its `PATH`. The install puts those programs in place and runs with the toolchain's
/// alone, as Vercel's does, so a `pnpm` a dependency installed never stands in for the one the build was given.
fn commands_of(spec: &DeploySpec, release: ReleaseCommand) -> Vec<(String, bool)> {
    [
        (&spec.build.install_command, false),
        (&spec.build.build_command, true),
        (&spec.build.release_command.clone().filter(|_| release.runs()), true),
    ]
    .into_iter()
    .filter_map(|(command, programs)| Some((command.clone()?, programs)))
    .collect()
}

/// The Bun a build output's functions ask for (decision 0159), now that its build has left it: fetched beside exactly
/// the runtime the build ran on, and kept as what the deploy runs on. Nothing on a server that provides no runtime.
fn bun_for_output(tools: &BuildTools<'_>, output: &mut DeploySpec) -> Result<(), String> {
    output.settle_bun();
    let (Some(toolchains), Some(ask)) = (tools.toolchains, output.bun_to_fetch()) else {
        return Ok(());
    };
    let provided = toolchains.provide(&ask).map_err(|error| error.to_string())?;
    say_parts(tools, &provided);
    output.build.toolchain = Some(provided.toolchain);
    Ok(())
}

/// What a first build asks for (a rebuild asks for exactly what its first build ran on): its preset's site program, or
/// else the one whose variable the build's variables set, at the version that variable names or at Vercel's default, as
/// Vercel fetches Hugo and Zola (decision 0157). A version that is not one fails the build, saying so.
fn program_asked(
    ask: Option<ToolchainAsk>,
    env: &[(String, String)],
) -> Result<Option<ToolchainAsk>, String> {
    let named = ProgramAsk::named_by(env);
    let mut ask = match (ask, named) {
        (Some(ask), _) => ask,
        (None, Some(_)) => ToolchainAsk::default(),
        (None, None) => return Ok(None),
    };
    if let Some(program) = ask.program.or(named) {
        let version = program.resolve(env).map_err(|error| error.to_string())?;
        ask.program = Some(version.ask());
    }
    Ok(Some(ask))
}

/// What a `.vercel/output` the build left says to serve (decision 0023), in place of what the config said:
/// the routes, static files and functions are the build's. What was already settled (the root, the
/// variables, the commands that ran, the warnings) is kept.
fn built_output(
    tools: &BuildTools<'_>,
    files: &dyn weft_ports::RepoFiles,
    spec: &DeploySpec,
) -> Result<Option<DeploySpec>, weft_ports::ConfigError> {
    if spec.source == ConfigKind::BuildOutput {
        return Ok(None);
    }
    let reader = tools.configs.iter().find(|source| source.kind() == ConfigKind::BuildOutput);
    let Some(mut output) = reader.map(|reader| reader.load(files)).transpose()?.flatten() else {
        return Ok(None);
    };
    let read = std::mem::take(&mut output.warnings);
    output.build.root_directory.clone_from(&spec.build.root_directory);
    output.build.env.clone_from(&spec.build.env);
    output.env.clone_from(&spec.env);
    output.build.install_command.clone_from(&spec.build.install_command);
    output.build.build_command.clone_from(&spec.build.build_command);
    output.build.toolchain = spec.build.toolchain;
    if output.crons.is_empty() {
        output.crons.clone_from(&spec.crons);
    }
    if output.images.is_none() {
        output.images.clone_from(&spec.images);
    }
    output.warnings = spec.warnings.clone();
    output.build.hook = spec.build.hook;
    crate::build_hook::routes(tools, files, &mut output)?;
    let file = spec.source.file();
    let dropped = [
        ("redirects", spec.redirects.len()),
        ("rewrites", spec.rewrites.len()),
        ("headers", spec.headers.len()),
    ];
    for (key, _) in dropped.into_iter().filter(|(_, count)| *count > 0) {
        output.warn(file, key, "not applied: the routes in .vercel/output/config.json decide this build's");
    }
    let unnamed = output.output.as_mut().map(|built| built.apply_function_rules(&spec.functions));
    for pattern in unnamed.unwrap_or_default() {
        output.warn(file, &format!("functions.{pattern}"), "names none of this build's functions");
    }
    output.warnings.extend(read);
    Ok(Some(output))
}

#[cfg(test)]
#[path = "server_build_tests.rs"]
mod tests;
