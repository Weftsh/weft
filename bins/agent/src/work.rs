//! A build job: the revision's build taken from the team's bucket when it is kept there (`shelf`), or made here
//! from its commit; then its deploy spec saved beside it, its variables kept, and its processes started, unless
//! it is an app moving here, which runs once it has arrived (decision 0071). One deployed from a folder is only ever
//! taken again, never made (decision 0096).

use std::io::Write;
use std::path::Path;

use weft_adapter_config_dockerfile::Dockerfile;
use weft_adapter_config_procfile::Procfile;
use weft_adapter_config_vercel::{BuildOutputApi, PlatformJson, VercelJson};
use weft_adapter_frameworks::PackageJson;
use weft_adapter_fs::FsRepo;
use weft_application::build_system::PrepareSystem;
use weft_application::{BuildOutcome, BuildRequest, BuildTools, ReleaseCommand, redact, run_build, secrets};
use weft_contracts::{AssignedJob, Work};
use weft_domain::{AppLimits, BuildHook, ConfigKind, DeploySpec, EnvTarget, RepoRef, RootDirectory};
use weft_ports::{ConfigSource, RepoFiles, Source};

use crate::Agent;
use crate::apps::AsTheApp;
use crate::folder::FolderSource;

/// Every file a deploy is configured by, in the order they win (decision 0077 for the Dockerfile).
const CONFIGS: [&dyn ConfigSource; 5] = [&BuildOutputApi, &PlatformJson, &VercelJson, &Procfile, &Dockerfile];

/// Adds a line of the agent's own to the build's log, where it is read with the build's output.
pub(crate) fn say(log: &Path, text: &str) {
    let file = std::fs::OpenOptions::new().append(true).create(true).open(log);
    if let Err(error) = file.and_then(|mut file| writeln!(file, "{text}")) {
        tracing::warn!(%error, "could not add a line to the build's log");
    }
}

/// What a build job leaves for the report, and for keeping the build afterwards.
#[derive(Debug, Default)]
pub(crate) struct Worked {
    pub(crate) warnings: Vec<String>,
    /// The commit built, which the report carries, and what it says of itself.
    pub(crate) built: crate::archive::Made,
    /// Built here rather than taken from the team's bucket: what is kept there once it is live.
    pub(crate) fresh: bool,
    /// What skipped it, when the project's own rules did (decision 0068): nothing was built or started.
    pub(crate) skipped: Option<String>,
    /// What the build keeps for the next one, sent to the team's bucket once it is reported (decision 0079).
    pub(crate) cache: Option<crate::build_cache::ProjectCache>,
    /// What the build runs, as its spec says, which the report carries (decision 0080).
    pub(crate) running: Option<weft_domain::Running>,
    /// A run's exit code, when its command ran to its end (decision 0083).
    pub(crate) exit_code: Option<i32>,
}

impl Agent {
    /// A build job (or a run, decision 0083), its output logged beside it and sent on as it is printed (decision 0053). Why it failed is
    /// redacted as its log is: it ends with what the build or the app printed, and it is kept on the deployment.
    pub(crate) fn work(&self, job: &AssignedJob, worked: &mut Worked) -> Result<(), String> {
        // Under the disk floor nothing new starts (decision 0185).
        if let Some(refusal) = self.floor.refusal() {
            return Err(refusal);
        }
        let Work::Build { project, revision, env, .. } = &job.work else {
            return self.run_command(job, worked);
        };
        self.refuse_if_stopped(project, revision)?;
        let done =
            self.apps.build_logs.start(&self.config.data_dir, project, revision, env).and_then(|log| {
                let done = self.build_and_launch(job, &log, worked);
                self.apps.build_logs.finish(project, revision);
                done
            });
        self.prune_toolchains();
        self.prune_images();
        done.map_err(|reason| redact(&reason, secrets(env)))
    }

    fn build_and_launch(&self, job: &AssignedJob, log: &Path, worked: &mut Worked) -> Result<(), String> {
        let Work::Build { project, revision, env, production, ahead, again, memory_mb, .. } = &job.work
        else {
            return Err("not a build".to_owned());
        };
        let builds = self.config.data_dir.join("builds").join(project);
        let workdir = builds.join(revision);
        fresh(&workdir).map_err(|e| format!("cannot prepare {}: {e}", workdir.display()))?;
        // A prebuild is built here for another server, and nothing of it runs here (decision 0094).
        if *ahead {
            return self.build_ahead(job, &workdir, log, worked);
        }
        // Again, and with no commit: a clone would be the tip of its branch, which nobody deployed (decision 0096).
        let restored = if job.work.is_taken_alone() {
            Some(self.restore_alone(project, revision, &workdir)?)
        } else {
            self.restore(project, revision, &workdir)
        };
        let spec = match restored {
            Some(restored) => {
                worked.built = restored.made();
                // What its build found, wherever it was built: a build server's warnings are the deploy's.
                let warnings =
                    restored.spec.warnings.iter().map(|w| format!("{}: {}: {}", w.file, w.key, w.message));
                worked.warnings.extend(warnings);
                // Its caches come with it, into the very build they were made beside (decision 0106).
                self.put_back_caches(project, revision, &restored.spec);
                restored.spec
            }
            None => {
                worked.fresh = true;
                let Some(spec) = self.build_here(job, &workdir, log, worked)? else {
                    // Skipped: its checkout is not kept, and nothing of it runs.
                    let _ = weft_folders::remove(&workdir);
                    return Ok(());
                };
                spec
            }
        };
        // What its routes fill goes first: the router compiles them once it finds the deploy spec (decision 0154).
        let vercel = crate::vercel_vars::of_build(&job.work, &spec, &worked.built);
        crate::route_vars::keep(&self.config.data_dir, project, revision, &spec, env, &vercel)?;
        let saved = serde_json::to_vec_pretty(&spec).map_err(|e| e.to_string()).and_then(|json| {
            std::fs::write(builds.join(format!("{revision}.deploy.json")), json).map_err(|e| e.to_string())
        });
        saved.map_err(|e| format!("built, but could not save its deploy spec: {e}"))?;
        worked.running = Some(weft_domain::Running::of(&spec));
        self.apps.save_env(project, revision, env)?;
        crate::vercel_vars::keep(&self.config.data_dir, project, revision, &vercel)?;
        self.refuse_if_stopped(project, revision)?;
        let table = self.asked_routes();
        // An app moving here is built, not run, until it has arrived (decision 0071).
        let key = weft_contracts::Upstreams::key(project, revision);
        if table.as_ref().is_some_and(|table| crate::moves::held_back(table).contains(&key)) {
            return Ok(());
        }
        let replicas = self.apps.replicas_of_live(self.last_routes().as_ref(), project, *production);
        let spread = crate::apps::is_spread(table.as_ref(), project, revision);
        let environment = if *production { EnvTarget::Production } else { EnvTarget::Preview };
        let limits = AppLimits::with_memory(environment, *memory_mb);
        self.apps.built_as(key, *production);
        self.apps.launch((project, revision), &spec, replicas, limits, spread, Some(log))?;
        // Stopped since it looked: what was started ends with the next pass over the apps, as no table routes it.
        self.refuse_if_stopped(project, revision)?;
        say(log, "weft:progress step=cutover done");
        // A preview is smoke-tested once it is routed to the server that runs it (decision 0084).
        if crate::smoke::due(*production, worked.fresh, *again) {
            let noted = crate::smoke::later(&self.config.data_dir, project, revision, self.apps.now());
            if let Err(error) = noted {
                tracing::warn!(%error, "a preview will not be smoke-tested");
            }
        }
        Ok(())
    }

    /// Clones the job's commit into `workdir` and builds it there; `None` when the project's own rules skip it.
    pub(crate) fn build_here(
        &self,
        job: &AssignedJob,
        workdir: &Path,
        log: &Path,
        worked: &mut Worked,
    ) -> Result<Option<DeploySpec>, String> {
        let Work::Build {
            project,
            revision,
            repo,
            branch,
            commit,
            env,
            root,
            token,
            pushed,
            production,
            toolchain,
            upload,
            build,
            worker_only,
            again,
            built_ahead,
            ..
        } = &job.work
        else {
            return Err("not a build".to_owned());
        };
        let repo = RepoRef::parse(repo).map_err(|e| e.to_string())?;
        let root = RootDirectory::parse(root.as_deref().unwrap_or_default()).map_err(|e| e.to_string())?;
        let said = |text: &str| say(log, text);
        // A deploy from a folder takes its archive in place of a clone (decision 0096).
        let folder = upload.as_deref().map(|archive| FolderSource {
            client: &self.client,
            archive,
            root: root.as_ref(),
            say: &said,
        });
        let source: &dyn Source = folder.as_ref().map_or(&*self.source, |folder| folder);
        // The project's folder, seeing the folders above it in the checkout: a monorepo's app takes its workspace's
        // package manager.
        let open = |dir: &Path| -> Box<dyn RepoFiles> { Box::new(FsRepo::within(workdir, dir)) };
        let cache = self.project_cache(project, *production, env, log);
        let hooks = |hook: BuildHook, dir: &Path| crate::build_hooks::put(hook, workdir, dir);
        let systems = self.systems();
        // The one command of a build that runs as the app does: no other is given a way to the app's services.
        let release = AsTheApp {
            apps: &self.apps,
            runner: &*self.runner,
            project,
            revision,
            production: Some(*production),
        };
        let tools = BuildTools {
            source,
            runner: &*self.runner,
            release: &release,
            open: &open,
            configs: &CONFIGS,
            detector: &PackageJson,
            images: self.images.as_deref(),
            cache: Some(&cache),
            toolchains: self.apps.toolchains(),
            hooks: Some(&hooks),
            systems: systems.as_ref().map(|prepare| prepare as &PrepareSystem<'_>),
            say: &said,
        };
        let spread = crate::apps::is_spread(self.asked_routes().as_ref(), project, revision);
        let release = ReleaseCommand::of(*again, *built_ahead, spread);
        let image = format!("localhost/weft-{}", project.to_ascii_lowercase());
        let request = BuildRequest {
            repo: &repo,
            branch,
            commit: commit.as_deref(),
            token: token.as_deref(),
            workdir,
            root: root.as_ref(),
            timeout: self.config.build_timeout,
            env,
            log: Some(log),
            pushed: *pushed,
            production: *production,
            release,
            image: &image,
            toolchain: toolchain.as_deref(),
            settings: Some(&**build),
            worker_only: *worker_only,
            deployment: crate::vercel_vars::deployment(&job.work),
        };
        let built = take_build(run_build(&request, &tools), cache, workdir, worked)?;
        // The X pixel the project's variables ask for (decision 2578) goes in now, with every page the build
        // leaves written: in the build's own folder, which is the deployment's and never committed, so no
        // page of the project's repository ever carries it.
        if let Some(spec) = &built
            && let Some(id) = env.get(crate::pixel::VARIABLE)
        {
            let dir = root.as_ref().map_or_else(|| workdir.to_path_buf(), |root| workdir.join(root.as_str()));
            crate::pixel::put(spec, &dir, id, &said)?;
        }
        Ok(built)
    }
}

/// Fills `worked` from a build outcome and keeps the cache when something was built.
fn take_build(
    outcome: BuildOutcome,
    cache: crate::build_cache::ProjectCache,
    workdir: &Path,
    worked: &mut Worked,
) -> Result<Option<DeploySpec>, String> {
    worked.built = crate::archive::Made { commit: outcome.commit, note: outcome.note };
    if let Some(spec) = &outcome.spec {
        let warnings = spec.warnings.iter().map(|w| format!("{}: {}: {}", w.file, w.key, w.message));
        worked.warnings.extend(warnings);
    }
    outcome.result?;
    if outcome.skipped.is_some() {
        worked.skipped = outcome.skipped;
        return Ok(None);
    }
    cache.settle();
    worked.cache = Some(cache);
    let spec = outcome.spec.unwrap_or_else(|| DeploySpec::empty(ConfigKind::Detected));
    crate::hosts::write(&spec, workdir)?;
    Ok(Some(spec))
}

/// An empty directory at `path`, whatever was there before.
pub(crate) fn fresh(path: &Path) -> std::io::Result<()> {
    weft_folders::remove(path)?;
    std::fs::create_dir_all(path)
}

#[cfg(test)]
#[path = "work_tests.rs"]
mod tests;
