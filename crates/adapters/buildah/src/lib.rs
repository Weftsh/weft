//! `ImageBuilder` over buildah (decision 0077): `buildah build` with the project's directory as the context, its
//! layers kept in a store of the project's own under its tag so the next build reuses them, and the image's
//! filesystem exported to the folder runc runs it from; `buildah inspect` then says how the image runs.
//!
//! buildah is run behind a wall (`wall`): a network, a root and processes of the build's own, so that nothing a
//! Dockerfile says (an `ADD` or a `FROM` that buildah itself fetches, a step that asks for the host's network, a mount
//! that asks for more than its folder) reaches the server's loopback, its cloud's metadata service, the agent's files or
//! another project's. And each project's production and its
//! previews keep their layers and cache mounts apart (`store`), and share the images they name to start from (`bases`).
//!
//! The export is staged in a fresh folder beside the checkout and moved into place (the revision's
//! `.weft-image/rootfs`) only after the build: a Dockerfile that `COPY . .` never sees it, and a link the repository
//! left there is replaced, never followed.
//!
//! buildah runs as whoever runs the agent, with no daemon: rootless where the agent is not root. Build arguments
//! (the project's build variables, secrets among them) go to it in a file only its user can read, never on its
//! command line, and its environment is the agent's minus everything else (its token among it). Each build runs
//! in a low-priority, CPU-, memory- and process-capped place (the agent's delegated cgroup first, else a systemd
//! scope, else nice) so it cannot starve the agent's heartbeats (decision 0194). Each build step is given a raised
//! `nofile` ulimit (decision 0204), so a real `npm install` does not hit `EMFILE`.

mod args;
mod bases;
mod build;
mod capped;
mod index;
mod nofile;
mod prune;
mod registries;
mod run;
mod staged;
mod store;
mod wall;

use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use serde::Deserialize;
use weft_domain::ImageConfig;
use weft_os::{PrivateDir, output_within};
use weft_ports::{ImageBuild, ImageBuildError, ImageBuilder};

use self::run::Limit;
use self::store::{Store, Stores};
use self::wall::Behind;

pub use nofile::{OPEN_FILES, raise as raise_open_files};

/// How long a program that only answers whether it is here may take.
const QUICK: Duration = Duration::from_secs(20);

/// What buildah is given of the agent's environment: where its settings are, and how to reach a registry.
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
    /// The pasta that makes a build's network: the one on `PATH`, but in a test.
    pasta: PathBuf,
    /// The agent's data folder, as the system names it: what a build does not see but for what it is given.
    data: PathBuf,
    stores: Stores,
}

impl Buildah {
    /// The buildah on `PATH`, keeping what it builds in the agent's data folder `data`, which is there already.
    #[must_use]
    pub fn new(data: &Path) -> Self {
        Self::with_program(PathBuf::from("buildah"), data)
    }

    fn with_program(program: PathBuf, data: &Path) -> Self {
        let data = data.canonicalize().unwrap_or_else(|_| data.to_owned());
        Self { program, pasta: PathBuf::from("pasta"), stores: Stores::new(&data), data }
    }

    /// Stops the builds an agent before this one left running as it was stopped, whose steps go on with no one to
    /// hold them to their time. Called as an agent starts, before it builds anything.
    pub fn stop_leftovers(&self) {
        let left = capped::stop_leftovers();
        if left > 0 {
            tracing::info!(builds = left, "buildah: stopped builds an agent before this one left running");
        }
    }

    /// Whether buildah can be run here.
    pub fn available(&self) -> bool {
        let asked = output_within(command_for(&self.program).arg("--version"), QUICK);
        asked.is_ok_and(|out| out.status.success())
    }

    /// Builds in `limit`, whatever `build` says of its time.
    fn build_within(&self, build: &ImageBuild<'_>, limit: &Limit) -> Result<ImageConfig, ImageBuildError> {
        let built = self.build_image(build, limit);
        // After every build, whether it succeeded, failed or was stopped: what it left unused goes now.
        if let Some(store) = build.cache.folder().and_then(|folder| self.stores.of(&folder).ok()) {
            self.prune(&store);
        }
        built
    }

    /// What buildah says when it is asked `args` of `store`, which takes no network, and whether it did as it was
    /// asked: why not, where it did not. Behind the wall as a build is, but for the network.
    fn ask<A: AsRef<OsStr>>(&self, store: &Store, args: &[A]) -> Result<(bool, String), String> {
        let own = build::private().map_err(|e| e.to_string())?;
        let args: Vec<OsString> =
            store.args().into_iter().chain(args.iter().map(|arg| arg.as_ref().to_owned())).collect();
        let (program, entry) = Behind::entry(is_root(), &self.program);
        let mut command = command_for(program);
        let tmp = store.tmp();
        let wall = self.behind(store, &own, &tmp, Path::new("/"), false);
        wall.close(&mut command, entry, (&self.program, &args)).map_err(|e| e.to_string())?;
        prune::run(command)
    }

    /// What buildah is given for whatever it does on `store`: the folders it works in, the base images that starts
    /// from, and how registries are reached; `signing_in`, also who signs in to them as whom.
    fn behind<'a>(
        &'a self,
        store: &Store,
        own: &'a PrivateDir,
        tmp: &'a Path,
        cwd: &'a Path,
        signing_in: bool,
    ) -> Behind<'a> {
        let mut reads: Vec<PathBuf> = store.bases().iter().map(Store::root).collect();
        reads.extend(registries::settings(signing_in));
        let blank = if signing_in { Vec::new() } else { registries::sign_ins() };
        Behind { reads, blank, writes: store.folders().to_vec(), own, tmp, cwd, pasta: &self.pasta }
    }

    fn inspect(&self, store: &Store, tag: &str) -> Result<ImageConfig, ImageBuildError> {
        let (read, said) = self
            .ask(store, &["inspect", "--type", "image", tag])
            .map_err(|why| ImageBuildError::Unavailable(format!("buildah inspect: {why}")))?;
        if !read {
            return Err(ImageBuildError::Failed(format!("the built image could not be read: {said}")));
        }
        let image: Inspected = serde_json::from_str(&said).map_err(|e| {
            ImageBuildError::Failed(format!("buildah described the image in a way Weft cannot read: {e}"))
        })?;
        Ok(image.oci.config.into())
    }
}

/// `program`, given only what it may see of the agent's environment.
fn command_for(program: &Path) -> Command {
    let mut command = Command::new(program);
    command.env_clear().envs(environment());
    command
}

fn environment() -> impl Iterator<Item = (&'static str, OsString)> {
    PASSED_THROUGH.iter().filter_map(|name| std::env::var_os(name).map(|value| (*name, value)))
}

fn is_root() -> bool {
    rustix::process::geteuid().is_root()
}

impl ImageBuilder for Buildah {
    fn build(&self, build: &ImageBuild<'_>) -> Result<ImageConfig, ImageBuildError> {
        self.build_within(build, &Limit::from_now(build.timeout))
    }

    fn prune_unused(&self) {
        self.prune_stores();
    }

    fn make_room(&self, enough: &dyn Fn() -> bool) -> bool {
        self.remove_unread_bases(enough)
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
mod testing;

#[cfg(test)]
#[path = "prune_tests.rs"]
mod prune_tests;

#[cfg(test)]
#[path = "installed_tests.rs"]
mod installed_tests;

#[cfg(test)]
#[path = "reach_tests.rs"]
mod reach_tests;

#[cfg(test)]
#[path = "context_tests.rs"]
mod context_tests;

#[cfg(test)]
#[path = "nofile_tests.rs"]
mod nofile_tests;

#[cfg(test)]
mod tests {
    use super::*;

    weft_testkit::image_builder_contract!(testing::Own::new("contract"));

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
}
