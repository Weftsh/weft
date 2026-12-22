//! `ImageBuilder` over buildah (decision 0077): `buildah build` with the project's directory as the context, its
//! layers kept in a store of the project's own under its tag so the next build reuses them, and the image's
//! filesystem exported to the folder runc runs it from; `buildah inspect` then says how the image runs.
//!
//! buildah is run behind a wall (`wall`): a network, mounts and processes of the build's own, so that nothing a
//! Dockerfile says (an `ADD` or a `FROM` that buildah itself fetches, a step that asks for the host's network) reaches
//! the server's loopback, its cloud's metadata service or the agent's files. And each project's production and its
//! previews keep their layers and cache mounts apart (`store`), the images they start from shared (`bases`).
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
mod base_images;
mod bases;
mod build;
mod capped;
mod index;
mod last_build;
mod nofile;
mod prune;
mod pull;
mod registries;
mod run;
mod staged;
mod store;
mod wall;

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde::Deserialize;
use weft_domain::ImageConfig;
use weft_domain::build_cache::BUILD_CACHE_LIMIT_BYTES;
use weft_ports::{ImageBuild, ImageBuildError, ImageBuilder};

use self::store::{Store, Stores};
use self::wall::Behind;

pub use nofile::{OPEN_FILES, raise as raise_open_files};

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
    /// The agent's data folder, as the system names it: what a build does not see but for what it is given.
    data: PathBuf,
    stores: Stores,
    /// The most a store's cache mounts may take, in bytes.
    caches_hold: u64,
    /// The most the layers of a build's earlier stages may take in its store, in bytes.
    stages_hold: u64,
    /// How long a build waits for a registry to say whether an image it starts from is still the newest.
    patience: pull::Patience,
    /// What removes a folder: `weft_folders::remove`, but where a test has it cut short.
    removes: fn(&Path) -> std::io::Result<()>,
}

impl Buildah {
    /// The buildah on `PATH`, keeping what it builds in the agent's data folder `data`, which is there already.
    #[must_use]
    pub fn new(data: &Path) -> Self {
        Self::with_program(PathBuf::from("buildah"), data)
    }

    fn with_program(program: PathBuf, data: &Path) -> Self {
        let data = data.canonicalize().unwrap_or_else(|_| data.to_owned());
        Self {
            program,
            stores: Stores::new(&data),
            data,
            caches_hold: BUILD_CACHE_LIMIT_BYTES,
            stages_hold: BUILD_CACHE_LIMIT_BYTES,
            patience: pull::Patience::default(),
            removes: weft_folders::remove,
        }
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
        command_for(&self.program).arg("--version").output().is_ok_and(|out| out.status.success())
    }

    /// buildah on `store`, for what needs no network. As root, in mounts of its own: it mounts its store's folder,
    /// which would stay mounted on the server.
    fn command(&self, store: &Store) -> Command {
        let mut command = if is_root() {
            let (program, entry) = Behind::entry(true, &self.program);
            let mut command = command_for(program);
            command.args(entry).arg(&self.program);
            command
        } else {
            command_for(&self.program)
        };
        command.args(store.args());
        command
    }

    fn inspect(&self, store: &Store, tag: &str) -> Result<ImageConfig, ImageBuildError> {
        let out = self
            .command(store)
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
        let built = self.build_image(build);
        // After every build, whether it succeeded, failed or was stopped: what it left unused goes now.
        let store = build.cache.folder().and_then(|folder| self.stores.of(&folder).ok());
        if let (Some(said), Some(log)) = (store.and_then(|store| self.prune(&store)), build.output) {
            run::say(log, &said);
        }
        built
    }

    fn prune_unused(&self) {
        self.prune_stores();
    }

    fn make_room(&self, enough: &dyn Fn() -> bool) -> bool {
        self.remove_stores(enough)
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
