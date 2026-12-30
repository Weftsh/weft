//! One build: what buildah is handed of it, the images it starts from brought in first, and buildah behind the wall.

use std::ffi::OsString;
use std::io::{Read, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};

use rustix::fs::OFlags;
use weft_domain::ImageConfig;
use weft_os::{PrivateDir, made_by_pasta};
use weft_ports::{ImageBuild, ImageBuildError, LARGEST_REPO_FILE};

use super::run::Limit;
use super::store::Store;
use super::wall::Behind;
use super::{Buildah, args, bases, capped, nofile, registries, run, staged};

/// Something buildah is run for behind the wall.
struct Task<'a> {
    /// The line its log starts with.
    label: String,
    args: Vec<OsString>,
    /// The folders it reads and those it changes, beside what buildah is given for its store and the one it runs in.
    reads: Vec<PathBuf>,
    writes: Vec<PathBuf>,
    /// Whether it is told who signs in to a registry as whom. Not where a step of the project's runs, which sees what
    /// buildah does.
    signs_in: bool,
    tmp: PathBuf,
    cwd: &'a Path,
    limit: &'a Limit,
    log: &'a Path,
}

impl Buildah {
    pub(crate) fn build_image(
        &self,
        build: &ImageBuild<'_>,
        limit: &Limit,
    ) -> Result<ImageConfig, ImageBuildError> {
        // Soft limit raised here too so a build path that skipped agent startup (tests) still inherits it.
        let _ = nofile::raise();
        let folder = build.cache.folder().ok_or_else(|| {
            ImageBuildError::Unavailable(format!("{:?} names no folder to keep its images in", build.cache))
        })?;
        let store = self.stores.of(&folder).map_err(unavailable("the project's images"))?;
        let building = store.building().map_err(unavailable("the project's images"))?;
        let context = build.context.canonicalize().map_err(unavailable("the build's context"))?;
        // Exported to a folder of Weft's own beside the checkout, never into the checkout: the revision's
        // `.weft-image/rootfs` would be in the context, and may be a link the repository committed.
        let staged = staged::StagedRootfs::prepare(build.rootfs)?;
        let rootfs = staged.path().canonicalize().map_err(unavailable("the image's filesystem"))?;
        let dest = rootfs.to_str().filter(|path| !path.contains(',')).ok_or_else(|| {
            ImageBuildError::Unavailable(format!("{} cannot be named to buildah", rootfs.display()))
        })?;
        let own = private()?;
        let dockerfile = hand_over_dockerfile(&context, build.dockerfile, &own)?;
        // Only the build arguments the Dockerfile declares: buildah warns of the others by name, which put a
        // project's secret variable names in its build log.
        let declared = args::declared_only(build.args, &dockerfile);
        write_args(&own.join("args"), &declared).map_err(unavailable("build arguments"))?;
        registries::ensure_dockerhub_search();
        let scratch = own.join("log");
        let log = build.output.unwrap_or(&scratch);
        for image in bases::bases(&dockerfile, &declared) {
            self.pull(&store, &image, limit, log)?;
        }

        // The network is the wall's: buildah's own way to one, where it has any, would lead around it.
        let mut args: Vec<OsString> = vec![
            "build".into(),
            "--layers".into(),
            "--pull=false".into(),
            "--network=host".into(),
            "--file".into(),
            own.join("Dockerfile").into(),
            "--tag".into(),
            build.tag.into(),
            "--build-arg-file".into(),
            own.join("args").into(),
            "--output".into(),
            format!("type=local,dest={dest}").into(),
        ];
        args.extend(nofile::argv().into_iter().flatten().map(OsString::from));
        args.push(context.clone().into());
        let outcome = self.behind_the_wall(
            &store,
            Task {
                label: format!("buildah build --file {} {}", build.dockerfile, build.context.display()),
                args,
                reads: vec![own.path().to_owned()],
                writes: vec![rootfs],
                signs_in: false,
                tmp: store.tmp(),
                cwd: &context,
                limit,
                log,
            },
        )?;
        if outcome.timed_out {
            return Err(ImageBuildError::TimedOut { seconds: limit.whole.as_secs(), said: outcome.tail });
        }
        if !outcome.succeeded {
            return Err(ImageBuildError::Failed(outcome.tail));
        }
        staged.install()?;
        let config = self.inspect(&store, build.tag);
        drop(building);
        config
    }

    /// Has the builds of `store` start from `image`, pulled into its own store of base images unless it was. Nothing but
    /// what the registry has by that name ever goes there, so buildah has no other image to take for it. What goes wrong
    /// is in the log and otherwise left to the build, which asks for the image again and says what became of it; but no
    /// time is left for a build once it ran out here.
    pub(crate) fn pull(
        &self,
        store: &Store,
        image: &str,
        limit: &Limit,
        log: &Path,
    ) -> Result<(), ImageBuildError> {
        let base = self.stores.base(image).map_err(unavailable("base images"))?;
        // Held until the project's store says that it reads it.
        let building = base.building().map_err(unavailable("base images"))?;
        if !base.pulled().exists() {
            // An empty folder to run in: nothing `image` could name on a disk is there.
            let tmp = PrivateDir::in_folder(&base.tmp(), "pull").map_err(unavailable("base images"))?;
            let outcome = self.behind_the_wall(
                &base,
                Task {
                    label: format!("buildah pull {image}"),
                    args: ["pull", image].map(OsString::from).to_vec(),
                    reads: Vec::new(),
                    writes: Vec::new(),
                    signs_in: true,
                    tmp: tmp.path().to_owned(),
                    cwd: tmp.path(),
                    limit,
                    log,
                },
            )?;
            if outcome.timed_out {
                return Err(ImageBuildError::TimedOut { seconds: limit.whole.as_secs(), said: outcome.tail });
            }
            // Without the mark the next build asks again, and buildah finds what it has of it.
            if !outcome.succeeded || std::fs::write(base.pulled(), "").is_err() {
                return Ok(());
            }
        }
        store.starts_from(&base, &building).map_err(unavailable("base images"))
    }

    /// Runs buildah on `store` behind the wall, under the server's build caps so a heavy build cannot starve the agent
    /// (decision 0194).
    fn behind_the_wall(&self, store: &Store, task: Task<'_>) -> Result<run::Outcome, ImageBuildError> {
        let own = private()?;
        let mut wall = self.behind(store, &own, &task.tmp, task.cwd, task.signs_in);
        wall.reads.extend(task.reads);
        wall.writes.extend(task.writes);
        wall.writes.push(task.cwd.to_owned());
        let args: Vec<OsString> = store.args().into_iter().chain(task.args).collect();
        let root = super::is_root();
        Behind::settle(root, Path::new("/etc")).map_err(unavailable("buildah's settings"))?;
        run::named(task.log, &task.label).map_err(unavailable("the build's log"))?;
        made_by_pasta(|| self.raised(&wall, &own, (root, &args), (task.limit, task.log)))
    }

    /// Raises `wall` and runs buildah behind it with `args`, once.
    fn raised(
        &self,
        wall: &Behind<'_>,
        own: &PrivateDir,
        (root, args): (bool, &[OsString]),
        (limit, log): (&Limit, &Path),
    ) -> Result<run::Outcome, ImageBuildError> {
        let (program, entry) = Behind::entry(root, &self.program);
        let capped::Wrapped { mut command, cgroup, .. } = capped::command(program, &capped::Caps::for_host());
        command.env_clear().envs(super::environment());
        wall.raise(&mut command, (root, entry), (&self.program, args), log)
            .map_err(unavailable("its network"))?;
        let errors = own.join("errors");
        let stop = || cgroup.iter().for_each(capped::BuildCgroup::kill);
        let printed = run::Printed { log, errors: &errors };
        let outcome = run::run(command, limit, &printed, &stop).map_err(unavailable("buildah"))?;
        // What it started and its cgroup go before anything reads what it left.
        drop(cgroup);
        if !wall.stood() && !outcome.timed_out {
            let why = std::fs::read_to_string(&errors).unwrap_or_default();
            return Err(ImageBuildError::Unavailable(format!(
                "a network of its own to build in, which pasta makes, could not be had: {}",
                why.trim()
            )));
        }
        Ok(outcome)
    }
}

/// `error`, said of `what`, as a build that could not be tried.
fn unavailable(what: &'static str) -> impl Fn(std::io::Error) -> ImageBuildError {
    move |error| ImageBuildError::Unavailable(format!("{what}: {error}"))
}

/// A folder of a run's own, out of the data folder: `/tmp` whatever `TMPDIR` says, as pasta may read nowhere else
/// under Ubuntu's AppArmor profile.
pub(crate) fn private() -> Result<PrivateDir, ImageBuildError> {
    PrivateDir::in_folder(Path::new("/tmp"), "weft-buildah").map_err(unavailable("a folder for the build"))
}

/// Copies the Dockerfile, and the ignore file that goes with it by its name, into the build's `own` folder, and answers
/// what the Dockerfile says. buildah is always handed a file called `Dockerfile`: by what a file is called it decides
/// how to read it, and it is to read this one as it stands.
fn hand_over_dockerfile(context: &Path, name: &str, own: &PrivateDir) -> Result<String, ImageBuildError> {
    let read = |name: &str| -> Result<Option<Vec<u8>>, ImageBuildError> {
        let Ok(path) = context.join(name).canonicalize() else { return Ok(None) };
        // A link the repository holds may lead anywhere, and what buildah cannot read in a Dockerfile it prints.
        if !path.starts_with(context) {
            return Err(ImageBuildError::Failed(format!("{name} is a link to a file outside the project")));
        }
        read_file(&path).map(Some).map_err(|why| ImageBuildError::Failed(format!("{name}{why}")))
    };
    let missing = || ImageBuildError::Failed(format!("there is no {name} in the project"));
    let dockerfile = read(name)?.ok_or_else(missing)?;
    std::fs::write(own.join("Dockerfile"), &dockerfile).map_err(unavailable("the Dockerfile"))?;
    for ending in [".containerignore", ".dockerignore"] {
        if let Some(ignore) = read(&format!("{name}{ending}"))? {
            std::fs::write(own.join(&format!("Dockerfile{ending}")), ignore)
                .map_err(unavailable("the Dockerfile's ignore file"))?;
        }
    }
    // Those of the whole project buildah reads where they are: held to what the others are, and no more.
    for ignore in [".containerignore", ".dockerignore"] {
        read(ignore)?;
    }
    Ok(String::from_utf8_lossy(&dockerfile).into_owned())
}

/// What the file at `path` holds, or what to say of it after its name. The agent reads it, outside the build's memory
/// limit, after the project's own commands ran: they may have left a file of any size, or a pipe nobody writes to.
pub(crate) fn read_file(path: &Path) -> Result<Vec<u8>, String> {
    let said = |error: std::io::Error| format!(": {error}");
    let wait_for_nothing = OFlags::NONBLOCK.bits().cast_signed();
    let file =
        std::fs::OpenOptions::new().read(true).custom_flags(wait_for_nothing).open(path).map_err(said)?;
    if !file.metadata().map_err(said)?.is_file() {
        return Err(" is not a file".to_owned());
    }
    let mut bytes = Vec::new();
    file.take(LARGEST_REPO_FILE + 1).read_to_end(&mut bytes).map_err(said)?;
    if bytes.len() as u64 > LARGEST_REPO_FILE {
        let limit = LARGEST_REPO_FILE >> 20;
        return Err(format!(" is larger than {limit} MB, more than Weft reads of one file"));
    }
    Ok(bytes)
}

/// Writes the build arguments to `path` (`KEY=value` lines), for the agent's user alone. A value buildah could not read
/// from one line is left out.
fn write_args(path: &Path, args: &[(String, String)]) -> std::io::Result<()> {
    let mut out = std::fs::OpenOptions::new().create_new(true).write(true).mode(0o600).open(path)?;
    for (key, value) in args.iter().filter(|(k, v)| !k.contains('=') && !format!("{k}{v}").contains('\n')) {
        writeln!(out, "{key}={value}")?;
    }
    Ok(())
}

#[cfg(test)]
#[path = "build_tests.rs"]
mod build_tests;
