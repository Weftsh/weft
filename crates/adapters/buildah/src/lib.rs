//! `ImageBuilder` over buildah (decision 0077): `buildah build` with the project's directory as the context, its
//! layers kept in buildah's own store under the project's tag so the next build reuses them, and the image's
//! filesystem exported to the folder runc runs it from; `buildah inspect` then says how the image runs.
//!
//! The export is staged in a fresh folder beside the checkout and moved into place (the revision's
//! `.weft-image/rootfs`) only after the build: a Dockerfile that `COPY . .` never sees it, and a link the repository
//! left there is replaced, never followed.
//!
//! buildah runs as whoever runs the agent, with no daemon: rootless where the agent is not root. Build arguments
//! (the project's build variables, secrets among them) go to it in a file only its user can read, never on its
//! command line, and its environment is the agent's minus everything else (its token among it). Each build runs
//! in a low-priority, CPU- and memory-capped place (the agent's delegated cgroup first, else a systemd scope, else
//! nice) so it cannot starve the agent's heartbeats (decision 0194). Each build step is given a raised `nofile`
//! ulimit (decision 0204), so a real `npm install` does not hit `EMFILE`.

mod args;
mod capped;
mod nofile;
mod prune;
mod registries;
mod run;
mod staged;

use std::sync::Arc;

use std::io::Write;
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::PathBuf;
use std::process::Command;

use serde::Deserialize;
use weft_domain::ImageConfig;
use weft_ports::{ImageBuild, ImageBuildError, ImageBuilder};

pub use nofile::{OPEN_FILES, raise as raise_open_files};

/// What buildah is given of the agent's environment: where its store and runtime files are, and how to reach a
/// registry.
const PASSED_THROUGH: [&str; 17] = [
    "PATH",
    "HOME",
    "USER",
    "LOGNAME",
    "LANG",
    "TMPDIR",
    "XDG_RUNTIME_DIR",
    "XDG_DATA_HOME",
    "XDG_CONFIG_HOME",
    "HTTP_PROXY",
    "HTTPS_PROXY",
    "NO_PROXY",
    "http_proxy",
    "https_proxy",
    "no_proxy",
    "SSL_CERT_FILE",
    "SSL_CERT_DIR",
];

#[derive(Debug, Clone)]
pub struct Buildah {
    program: PathBuf,
    builds: Arc<prune::Builds>,
}

impl Default for Buildah {
    fn default() -> Self {
        Self { program: PathBuf::from("buildah"), builds: Self::with_builds(PathBuf::from("buildah")) }
    }
}

impl Buildah {
    /// buildah at `program`, for a test that runs it against a store of its own.
    #[cfg(test)]
    fn at(program: PathBuf) -> Self {
        Self { builds: Self::with_builds(program.clone()), program }
    }

    /// Stops the builds an agent before this one left running as it was stopped, whose steps go on with no one to
    /// hold them to their time. Called as an agent starts, before it builds anything.
    pub fn stop_leftovers(&self) {
        let left = capped::stop_leftovers();
        if left > 0 {
            eprintln!("buildah: stopped {left} build(s) an agent before this one left running");
        }
    }

    /// Whether buildah can be run here.
    pub fn available(&self) -> bool {
        self.command().arg("--version").output().is_ok_and(|out| out.status.success())
    }

    fn command(&self) -> Command {
        Self::command_for(&self.program)
    }

    /// buildah at `program`, given only what it may see of the agent's environment.
    fn command_for(program: &std::path::Path) -> Command {
        let mut command = Command::new(program);
        command.env_clear().envs(PASSED_THROUGH.iter().filter_map(|k| std::env::var_os(k).map(|v| (k, v))));
        command
    }

    /// As `command_for`, under the host's build caps so a heavy build cannot starve the agent (decision 0194).
    fn build_command(&self) -> capped::Wrapped {
        let mut wrapped = capped::command(&self.program, &capped::Caps::for_host());
        wrapped
            .command
            .env_clear()
            .envs(PASSED_THROUGH.iter().filter_map(|k| std::env::var_os(k).map(|v| (k, v))));
        wrapped
    }

    fn inspect(&self, tag: &str) -> Result<ImageConfig, ImageBuildError> {
        let out = self
            .command()
            .args(["inspect", "--type", "image", tag])
            .output()
            .map_err(|e| ImageBuildError::Unavailable(format!("buildah inspect: {e}")))?;
        if !out.status.success() {
            let why = String::from_utf8_lossy(&out.stderr).trim().to_owned();
            return Err(ImageBuildError::Failed(format!("the built image could not be read: {why}")));
        }
        let image: Inspected = serde_json::from_slice(&out.stdout).map_err(|e| {
            ImageBuildError::Failed(format!("buildah described the image in a way Weft cannot read: {e}"))
        })?;
        Ok(image.oci.config.into())
    }
}

impl ImageBuilder for Buildah {
    fn build(&self, build: &ImageBuild<'_>) -> Result<ImageConfig, ImageBuildError> {
        // Counted as under way until this returns, then what it left unused is pruned.
        let _under_way = self.builds.start();
        self.build_image(build)
    }

    fn prune_unused(&self) {
        self.prune_store();
    }
}

impl Buildah {
    fn build_image(&self, build: &ImageBuild<'_>) -> Result<ImageConfig, ImageBuildError> {
        // Soft limit raised here too so a build path that skipped agent startup (tests) still inherits it.
        let _ = nofile::raise();
        // Exported to a folder of Weft's own beside the checkout, never into the checkout: the revision's
        // `.weft-image/rootfs` would be in the context, and may be a link the repository committed.
        let staged = staged::StagedRootfs::prepare(build.rootfs)?;
        let rootfs =
            staged.path().to_str().filter(|path| !path.contains(',')).map(str::to_owned).ok_or_else(
                || {
                    ImageBuildError::Unavailable(format!(
                        "{} cannot be named to buildah",
                        staged.path().display()
                    ))
                },
            )?;
        // Only the build arguments the Dockerfile declares: buildah warns of the others by name, which put a
        // project's secret variable names in its build log.
        let dockerfile = std::fs::read_to_string(build.context.join(build.dockerfile)).unwrap_or_default();
        let declared = args::declared_only(build.args, &dockerfile);
        let args = ArgFile::write(&declared)
            .map_err(|e| ImageBuildError::Unavailable(format!("build arguments: {e}")))?;
        registries::ensure_dockerhub_search();
        let capped::Wrapped { mut command, cgroup, .. } = self.build_command();
        command.args(["build", "--layers", "--pull=false"]);
        if let Some([flag, value]) = nofile::argv() {
            command.args([&flag, &value]);
        }
        command
            .arg("--file")
            .arg(build.context.join(build.dockerfile))
            .args(["--tag", build.tag, "--build-arg-file"])
            .arg(args.path())
            .arg("--output")
            .arg(format!("type=local,dest={rootfs}"))
            .arg(build.context)
            .current_dir(build.context);
        let label = format!("buildah build --file {} {}", build.dockerfile, build.context.display());
        let stop = || cgroup.iter().for_each(capped::BuildCgroup::kill);
        let outcome = run::run(command, &label, build.timeout, build.output, &stop)
            .map_err(|e| ImageBuildError::Unavailable(format!("buildah: {e}")))?;
        // Temporary build cgroup removed once the child (and its tree) have left it.
        drop(cgroup);
        drop(args);
        if outcome.timed_out {
            return Err(ImageBuildError::TimedOut(build.timeout.as_secs()));
        }
        if !outcome.succeeded {
            return Err(ImageBuildError::Failed(outcome.tail));
        }
        staged.install()?;
        self.inspect(build.tag)
    }
}

/// The build arguments in a file of their own (`KEY=value` lines), in a folder only this user may open, removed
/// when dropped. A value buildah could not read from one line is left out.
struct ArgFile {
    dir: PathBuf,
}

impl ArgFile {
    fn write(args: &[(String, String)]) -> std::io::Result<Self> {
        let unique = format!("weft-buildah-{}-{}", std::process::id(), run::nanos());
        let dir = std::env::temp_dir().join(unique);
        std::fs::create_dir(&dir)?;
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700))?;
        let file = Self { dir };
        let mut out =
            std::fs::OpenOptions::new().create_new(true).write(true).mode(0o600).open(file.path())?;
        for (key, value) in args.iter().filter(|(k, v)| !k.contains('=') && !format!("{k}{v}").contains('\n'))
        {
            writeln!(out, "{key}={value}")?;
        }
        Ok(file)
    }

    fn path(&self) -> PathBuf {
        self.dir.join("args")
    }
}

impl Drop for ArgFile {
    fn drop(&mut self) {
        // Removed whether or not the build succeeded; a folder left behind is only readable by this user.
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// What `buildah inspect --type image` says, as far as Weft reads it.
#[derive(Deserialize)]
struct Inspected {
    #[serde(rename = "OCIv1")]
    oci: Oci,
}

#[derive(Deserialize)]
struct Oci {
    #[serde(default)]
    config: OciConfig,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "PascalCase")]
struct OciConfig {
    #[serde(default)]
    entrypoint: Option<Vec<String>>,
    #[serde(default)]
    cmd: Option<Vec<String>>,
    #[serde(default)]
    env: Option<Vec<String>>,
    #[serde(default)]
    working_dir: Option<String>,
    #[serde(default)]
    exposed_ports: Option<serde_json::Map<String, serde_json::Value>>,
}

impl From<OciConfig> for ImageConfig {
    fn from(oci: OciConfig) -> Self {
        let env = oci.env.unwrap_or_default();
        let ports = oci.exposed_ports.unwrap_or_default();
        Self {
            entrypoint: oci.entrypoint.unwrap_or_default(),
            cmd: oci.cmd.unwrap_or_default(),
            env: ImageConfig::env_from_lines(env.iter().map(String::as_str)),
            working_dir: oci.working_dir.filter(|dir| !dir.is_empty()),
            exposed_ports: ImageConfig::tcp_ports(ports.keys().map(String::as_str)),
        }
    }
}

#[cfg(test)]
#[path = "prune_tests.rs"]
mod prune_tests;

#[cfg(test)]
#[path = "context_tests.rs"]
mod context_tests;

#[cfg(test)]
#[path = "nofile_tests.rs"]
mod nofile_tests;

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;

    fn builder() -> Buildah {
        let buildah = Buildah::default();
        assert!(buildah.available(), "these tests need buildah: `apt install buildah` (decision 0077)");
        buildah
    }

    weft_testkit::image_builder_contract!(builder());

    #[test]
    fn reads_how_an_image_runs_from_what_buildah_says() {
        let text = r#"{"OCIv1": {"config": {"Entrypoint": ["docker-entrypoint.sh"], "Cmd": ["node", "server.js"],
            "Env": ["PATH=/usr/local/bin:/usr/bin", "NODE_VERSION=22.11.0"], "WorkingDir": "/app",
            "ExposedPorts": {"3000/tcp": {}, "9229/tcp": {}, "53/udp": {}}}}, "Docker": {}}"#;
        let config: ImageConfig = serde_json::from_str::<Inspected>(text).unwrap().oci.config.into();
        assert_eq!(config.args(), ["docker-entrypoint.sh", "node", "server.js"]);
        assert_eq!(config.env.get(1), Some(&("NODE_VERSION".to_owned(), "22.11.0".to_owned())));
        assert_eq!(
            (config.working_dir(), config.exposed_ports.as_slice()),
            ("/app", [3000, 9229].as_slice())
        );
        let bare: ImageConfig =
            serde_json::from_str::<Inspected>(r#"{"OCIv1": {}}"#).unwrap().oci.config.into();
        assert_eq!(bare, ImageConfig::default());
    }

    /// A project's variables the Dockerfile does not declare as ARG are not handed to buildah, so its warning
    /// "one or more build args were not consumed: [...]" never names a secret variable in the build log; the
    /// ones it declares still reach the build.
    #[test]
    fn keeps_undeclared_secret_variables_out_of_the_build_and_its_log() {
        let dir = weft_testkit::TempDir::new("buildah-args");
        let context = dir.path().join("context");
        std::fs::create_dir_all(&context).unwrap();
        std::fs::write(
            context.join("Dockerfile"),
            "FROM scratch\nARG GREETING=unset\nENV GREETING=$GREETING\n",
        )
        .unwrap();
        let rootfs = dir.path().join("rootfs");
        let log = dir.path().join("build.log");
        let args: Vec<(String, String)> =
            [("GREETING", "hello"), ("SECRET_KEY", "s3cr3t"), ("DATABASE_URL", "p")]
                .iter()
                .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
                .collect();
        let config = builder()
            .build(&ImageBuild {
                context: &context,
                dockerfile: "Dockerfile",
                tag: "localhost/weft-buildah-args:latest",
                args: &args,
                rootfs: &rootfs,
                timeout: std::time::Duration::from_secs(120),
                output: Some(&log),
            })
            .unwrap();
        let text = std::fs::read_to_string(&log).unwrap();
        assert!(!text.contains("not consumed"), "{text}");
        assert!(!text.contains("SECRET_KEY") && !text.contains("DATABASE_URL"), "{text}");
        let env = |key: &str| config.env.iter().find(|(k, _)| k == key).map(|(_, v)| v.as_str());
        assert_eq!(env("GREETING"), Some("hello"), "a declared ARG reaches the build: {:?}", config.env);
    }

    #[test]
    fn hands_build_arguments_over_in_a_file_only_its_user_can_read() {
        let args = [
            ("TOKEN".to_owned(), "s3cr3t".to_owned()),
            ("MULTI".to_owned(), "two\nlines".to_owned()),
            ("A=B".to_owned(), "c".to_owned()),
        ];
        let file = ArgFile::write(&args).unwrap();
        let path = file.path();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "TOKEN=s3cr3t\n");
        let mode = |p: &Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
        assert_eq!((mode(&path), mode(path.parent().unwrap())), (0o600, 0o700));
        drop(file);
        assert!(!path.exists(), "removed once the build is done");
    }
}
