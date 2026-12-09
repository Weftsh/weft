//! Runtimes from Weft (decision 0090): Node and package managers published in a mirror in a folder, as nodejs.org and
//! the npm registry publish them, for a server's agent to fetch, check and keep; Hugo and Zola, as GitHub publishes
//! them, in `programs`.
//!
//! Each Node stands in for itself: `node --version` says its version, and anything else is run by the machine's own
//! Node (every CI runner has one), so an app's server runs and `node --version` from inside it says which Node its
//! process was given. Its npm, and each package manager, says its version and does nothing else.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use cucumber::{given, then};
use weft_adapter_toolchains::mirror::{File, Mirror};
use weft_domain::{Version, node_platform};
use weft_testkit::TempDir;

use crate::world::Weft;

/// What the scenario's nodejs.org and npm registry publish, in a folder.
#[derive(Debug)]
pub(crate) struct Published {
    pub(crate) mirror: Mutex<Mirror>,
    /// The sums the scenario's agents pin, as Weft pins Zola's (`<sha256>  <archive>` lines).
    pub(crate) pins: Mutex<String>,
    _folder: TempDir,
}

impl Published {
    /// `WEFT_NODE_DIST` and `WEFT_NPM_REGISTRY` for it.
    pub(crate) fn addresses(&self) -> (String, String) {
        let mirror = self.mirror.lock().unwrap();
        (mirror.node_dist(), mirror.registry())
    }
}

/// The machine's own Node, found on this process's `PATH`, which each stand-in hands what it does not answer itself.
fn machines_node() -> PathBuf {
    let path = std::env::var_os("PATH").unwrap_or_default();
    std::env::split_paths(&path)
        .map(|dir| dir.join("node"))
        .find(|node| node.is_file())
        .expect("the features need Node 18 or later on PATH")
}

/// This machine's processor, as the agents the scenario starts read it.
pub(super) fn arch() -> weft_domain::connect::Arch {
    match std::env::consts::ARCH {
        "aarch64" => weft_domain::connect::Arch::Aarch64,
        _ => weft_domain::connect::Arch::X86_64,
    }
}

fn platform() -> &'static str {
    node_platform(arch())
}

pub(super) fn published(world: &mut Weft) -> Arc<Published> {
    Arc::clone(world.runtimes.get_or_insert_with(|| {
        let folder = TempDir::new("features-runtimes");
        let mirror = Mirror::new(folder.path()).unwrap();
        Arc::new(Published { mirror: Mutex::new(mirror), pins: Mutex::default(), _folder: folder })
    }))
}

#[given("Node 20.18.1, 22.11.0 (LTS) and 23.3.0 are published")]
fn node_is_published(world: &mut Weft) {
    let published = published(world);
    for (version, lts) in [("20.18.1", Some("Iron")), ("22.11.0", Some("Jod")), ("23.3.0", None)] {
        publish_node(&published, version, lts);
    }
}

#[given(regex = r"^Node (\S+), a newer LTS release, is published since$")]
fn a_newer_lts_is_published(world: &mut Weft, version: String) {
    publish_node(&published(world), &version, Some("Krypton"));
}

/// Node `version` as the scenario's nodejs.org publishes it: a `bin/node` that says its version and hands everything
/// else to the machine's own Node, and a `bin/npm` that says its version.
fn publish_node(published: &Published, version: &str, lts: Option<&str>) {
    let node = format!(
        "#!/bin/sh\nif [ \"$1\" = --version ]; then echo v{version}; exit 0; fi\nexec {} \"$@\"\n",
        machines_node().display()
    );
    let npm = "#!/bin/sh\necho 10.9.0\n";
    let files = [
        File { path: "bin/node", contents: node.as_bytes(), mode: 0o755 },
        File { path: "bin/npm", contents: npm.as_bytes(), mode: 0o755 },
    ];
    let version = Version::parse(version).unwrap();
    published.mirror.lock().unwrap().node(version, lts, platform(), &files).unwrap();
}

#[given("pnpm 9.15.0 is published, and is pnpm's latest")]
fn pnpm_is_published(world: &mut Weft) {
    let published = published(world);
    let mirror = published.mirror.lock().unwrap();
    let pnpm = b"#!/bin/sh\necho 9.15.0\n";
    let files = [File { path: "bin/pnpm.cjs", contents: pnpm, mode: 0o644 }];
    mirror.package("pnpm", Version::new(9, 15, 0), &[("pnpm", "bin/pnpm.cjs")], &files, true).unwrap();
}

/// Bun `version` as the npm registry publishes it, one package per kind of server: a `bin/bun` that says its version
/// and hands everything else to the machine's own Node, marking the process it starts as Bun's, so what runs in it can
/// say which runtime started it.
#[given(regex = r"^Bun (\S+) is published, and is Bun's latest$")]
fn bun_is_published(world: &mut Weft, version: String) {
    let published = published(world);
    let mirror = published.mirror.lock().unwrap();
    let bun = format!(
        "#!/bin/sh\nif [ \"$1\" = --version ]; then echo {version}; exit 0; fi\nWEFT_STAND_IN=bun exec {} \"$@\"\n",
        machines_node().display()
    );
    let files = [File { path: "bin/bun", contents: bun.as_bytes(), mode: 0o755 }];
    let parsed = Version::parse(&version).unwrap();
    for package in ["@oven/bun-linux-x64", "@oven/bun-linux-x64-baseline", "@oven/bun-linux-aarch64"] {
        mirror.package(package, parsed, &[], &files, true).unwrap();
    }
}

#[given("pnpm 12.26.0 is published as a program for each kind of server, and is pnpm's latest")]
fn pnpm_12_is_published(world: &mut Weft) {
    let published = published(world);
    let mirror = published.mirror.lock().unwrap();
    mirror.pnpm_from_12(Version::new(12, 26, 0), "#!/bin/sh\necho 12.26.0\n", true).unwrap();
}

#[given(regex = r"^pnpm (\S+) is published$")]
fn pnpm_version_is_published(world: &mut Weft, version: String) {
    let published = published(world);
    let mirror = published.mirror.lock().unwrap();
    let pnpm = format!("#!/bin/sh\necho {version}\n");
    let files = [File { path: "bin/pnpm.cjs", contents: pnpm.as_bytes(), mode: 0o644 }];
    let version = Version::parse(&version).unwrap();
    mirror.package("pnpm", version, &[("pnpm", "bin/pnpm.cjs")], &files, false).unwrap();
}

/// A `pnpm-lock.yaml` beside the repository's package.json, at the top as pnpm writes it.
#[given(regex = r"^its pnpm-lock\.yaml says lockfileVersion (\S+)$")]
fn its_pnpm_lockfile(world: &mut Weft, version: String) {
    let (_, files) = world.repository.as_mut().expect("a repository is described first");
    let lockfile = format!("lockfileVersion: {version}\n\nsettings:\n  autoInstallPeers: true\n");
    files.push(("pnpm-lock.yaml".to_owned(), lockfile));
}

#[given("Node 22.11.0's archive was changed after its sums were published")]
fn node_was_tampered_with(world: &mut Weft) {
    let published = published(world);
    published.mirror.lock().unwrap().tamper_node(Version::new(22, 11, 0), platform()).unwrap();
}

/// A repository with a package.json (asking for a Node, naming a package manager, when given) and a vercel.json that
/// says what it builds and where the build leaves its files.
#[given(
    regex = r#"^the repository (\S+) has a package\.json(?: asking for Node "([^"]+)")?(?: with packageManager "([^"]+)")? that builds with "(.+)" into "([^"]+)"$"#
)]
fn a_package_json(
    world: &mut Weft,
    repo: String,
    node: String,
    manager: String,
    build: String,
    output: String,
) {
    let mut package = serde_json::json!({ "name": "shop", "private": true });
    if !node.is_empty() {
        package["engines"] = serde_json::json!({ "node": node });
    }
    if !manager.is_empty() {
        package["packageManager"] = manager.into();
    }
    let config = serde_json::json!({ "buildCommand": build, "outputDirectory": output });
    let files = vec![
        ("package.json".to_owned(), package.to_string()),
        ("vercel.json".to_owned(), config.to_string()),
    ];
    world.repository = Some((repo, files));
}

/// A Procfile's web process answers each request with what `node --version` says inside it.
#[given(
    regex = r#"^the repository (\S+) has a package\.json asking for Node "([^"]+)" and a Procfile whose web process answers with its Node version$"#
)]
fn an_app_saying_its_node(world: &mut Weft, repo: String, node: String) {
    let package = serde_json::json!({ "name": "shop", "private": true, "engines": { "node": node } });
    let server = r#"const { execSync } = require("child_process");
require("http")
  .createServer((req, res) => res.end(execSync("node --version").toString().trim()))
  .listen(Number(process.env.PORT), "127.0.0.1");
"#;
    let files = vec![
        ("package.json".to_owned(), package.to_string()),
        ("Procfile".to_owned(), "web: node server.js\n".to_owned()),
        ("server.js".to_owned(), server.to_owned()),
    ];
    world.repository = Some((repo, files));
}

#[given("a server that fetches each repository's runtime is connected")]
async fn a_server_that_fetches_runtimes(world: &mut Weft) {
    assert!(world.runtimes.is_some(), "nothing is published for it to fetch");
    super::builds::connect(world).await;
}

#[then(regex = r"^the server keeps no Node (\S+)$")]
fn keeps_no_node(world: &mut Weft, version: String) {
    let data = world.agent_data.as_ref().expect("no server is connected");
    let kept = data.path().join("toolchains/node").join(&version);
    assert!(!kept.exists(), "{} is kept", kept.display());
    let staged = std::fs::read_dir(data.path().join("toolchains/node")).into_iter().flatten().count();
    assert_eq!(staged, 0, "something half-fetched is left beside the kept versions");
}

/// The toolchains an agent fetches from what the scenario published, kept in its data folder.
pub(super) fn toolchains(published: &Published, data: &Path) -> weft_adapter_toolchains::ServerToolchains {
    let (dist, registry) = published.addresses();
    let (releases, api) = {
        let mirror = published.mirror.lock().unwrap();
        (mirror.github_releases(), mirror.github_api())
    };
    weft_adapter_toolchains::ServerToolchains::new(data.join("toolchains"), Some(&dist), &registry, None)
        .unwrap()
        .with_github(&releases, &api)
        .pinning(&published.pins.lock().unwrap())
}
