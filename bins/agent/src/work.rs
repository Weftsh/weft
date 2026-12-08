//! A build job: the revision's build taken from the team's bucket when it is kept there (`shelf`), or made here
//! from its commit; then its deploy spec saved beside it, its variables kept, and its processes started, unless
//! it is an app moving here, which runs once it has arrived (decision 0071).

use std::io::Write;
use std::path::Path;

use weft_adapter_config_dockerfile::Dockerfile;
use weft_adapter_config_procfile::Procfile;
use weft_adapter_config_vercel::{BuildOutputApi, FUNCTION_HOST, FUNCTION_LIMITS, PlatformJson, VercelJson};
use weft_adapter_frameworks::PackageJson;
use weft_adapter_fs::FsRepo;
use weft_application::{BuildRequest, BuildTools, redact, run_build, secrets};
use weft_contracts::{AssignedJob, Work};
use weft_domain::{ConfigKind, DeploySpec, RepoRef, RootDirectory};
use weft_ports::{ConfigSource, RepoFiles, Source};

use crate::Agent;
use crate::folder::FolderSource;

/// Every file a deploy is configured by, in the order they win (decision 0077 for the Dockerfile).
const CONFIGS: [&dyn ConfigSource; 5] = [&BuildOutputApi, &PlatformJson, &VercelJson, &Procfile, &Dockerfile];

/// What runs a build's Node functions (decision 0023), written beside a build that has some.
const FUNCTION_HOST_SCRIPT: &str = include_str!("function-host.mjs");

/// Adds a line of the agent's own to the build's log, where it is read with the build's output.
pub(crate) fn say(log: &Path, text: &str) {
    let file = std::fs::OpenOptions::new().append(true).create(true).open(log);
    if let Err(error) = file.and_then(|mut file| writeln!(file, "{text}")) {
        eprintln!("could not add a line to the build's log: {error}");
    }
}

/// What a build job leaves for the report, and for keeping the build afterwards.
#[derive(Debug, Default)]
pub(crate) struct Worked {
    pub(crate) warnings: Vec<String>,
    /// The commit built, which the report carries.
    pub(crate) built: Option<String>,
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
        let Work::Build { project, revision, env, .. } = &job.work else {
            return self.run_command(job, worked);
        };
        let done =
            self.apps.build_logs.start(&self.config.data_dir, project, revision, env).and_then(|log| {
                let done = self.build_and_launch(job, &log, worked);
                self.apps.build_logs.finish(project, revision);
                done
            });
        self.prune_toolchains();
        done.map_err(|reason| redact(&reason, secrets(env)))
    }

    fn build_and_launch(&self, job: &AssignedJob, log: &Path, worked: &mut Worked) -> Result<(), String> {
        let Work::Build { project, revision, env, production, ahead, again, .. } = &job.work else {
            return Err("not a build".to_owned());
        };
        let builds = self.config.data_dir.join("builds").join(project);
        let workdir = builds.join(revision);
        fresh(&workdir).map_err(|e| format!("cannot prepare {}: {e}", workdir.display()))?;
        // A prebuild is built here for another server, and nothing of it runs here (decision 0094).
        if *ahead {
            return self.build_ahead(job, &workdir, log, worked);
        }
        let spec = match self.restore(project, revision, &workdir) {
            Some(restored) => {
                worked.built = restored.commit;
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
                    let _ = std::fs::remove_dir_all(&workdir);
                    return Ok(());
                };
                spec
            }
        };
        let saved = serde_json::to_vec_pretty(&spec).map_err(|e| e.to_string()).and_then(|json| {
            std::fs::write(builds.join(format!("{revision}.deploy.json")), json).map_err(|e| e.to_string())
        });
        saved.map_err(|e| format!("built, but could not save its deploy spec: {e}"))?;
        worked.running = Some(weft_domain::Running::of(&spec));
        self.apps.save_env(project, revision, env)?;
        let table = self.last_routes();
        // An app moving here is built, not run, until it has arrived (decision 0071).
        let key = weft_contracts::Upstreams::key(project, revision);
        if table.as_ref().is_some_and(|table| crate::moves::held_back(table).contains(&key)) {
            return Ok(());
        }
        let replicas = self.apps.replicas_of_live(table.as_ref(), project, *production);
        self.apps.launch(project, revision, &spec, replicas, *production)?;
        // A preview is smoke-tested once it is routed to the server that runs it (decision 0084).
        if crate::smoke::due(*production, worked.fresh, *again) {
            let noted = crate::smoke::later(&self.config.data_dir, project, revision, self.apps.now());
            if let Err(why) = noted {
                eprintln!("{revision}: {why}");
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
        let source: &dyn Source = match &folder {
            Some(folder) => folder,
            None => &*self.source,
        };
        // The project's folder, seeing the folders above it in the checkout: a monorepo's app takes its workspace's
        // package manager.
        let open = |dir: &Path| -> Box<dyn RepoFiles> { Box::new(FsRepo::within(workdir, dir)) };
        let cache = self.project_cache(project, *production, env, log);
        let tools = BuildTools {
            source,
            runner: &*self.runner,
            open: &open,
            configs: &CONFIGS,
            detector: &PackageJson,
            images: self.images.as_deref(),
            cache: Some(&cache),
            toolchains: self.apps.toolchains(),
            say: &said,
        };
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
            image: &image,
            toolchain: toolchain.as_ref(),
            settings: Some(&**build),
        };
        let outcome = run_build(&request, &tools);
        worked.built.clone_from(&outcome.commit);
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
        function_host(&spec, workdir)?;
        Ok(Some(spec))
    }
}

/// Writes the host for a build output's Node functions, and their time limits, beside the build, when it has any.
fn function_host(spec: &DeploySpec, workdir: &Path) -> Result<(), String> {
    let Some(output) = spec.output.as_ref().filter(|output| !output.functions.is_empty()) else {
        return Ok(());
    };
    let dir =
        spec.root().ok().flatten().map_or_else(|| workdir.to_path_buf(), |root| workdir.join(root.as_str()));
    let host = dir.join(FUNCTION_HOST);
    let limits = serde_json::to_vec(&output.time_limits).unwrap_or_default();
    let written = host
        .parent()
        .map_or(Ok(()), std::fs::create_dir_all)
        .and_then(|()| std::fs::write(&host, FUNCTION_HOST_SCRIPT))
        .and_then(|()| std::fs::write(dir.join(FUNCTION_LIMITS), limits));
    written.map_err(|e| format!("built, but could not write the function host: {e}"))
}

/// An empty directory at `path`, whatever was there before.
pub(crate) fn fresh(path: &Path) -> std::io::Result<()> {
    match std::fs::remove_dir_all(path) {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => return Err(error),
        _ => {}
    }
    std::fs::create_dir_all(path)
}
