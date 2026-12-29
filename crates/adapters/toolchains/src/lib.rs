//! Toolchains over nodejs.org's dist and the npm registry (decision 0090): the Node release a repository's ask
//! chooses, checked against its release's `SHASUMS256.txt`, and its package manager from the registry, checked against
//! the registry's integrity and any hash `packageManager` pins; and Hugo or Zola from their GitHub releases (decision
//! 0157), checked against Hugo's sums, a sum Weft pins or GitHub's digest; each kept in a folder of its own on the
//! server until nothing has used it for a while. Calls block (`ureq`); a `file://` address reads a folder (`mirror`).

mod fetch;
mod kept;
pub mod mirror;
mod native;
mod node;
mod packages;
mod programs;
mod unpack;

use std::path::{Path, PathBuf};
use std::time::Duration;

use weft_domain::connect::Arch;
use weft_domain::{ManagerTool, ProgramVersion, SiteProgram, Toolchain, ToolchainAsk, node_platform};
use weft_ports::{Provided, ToolchainError, Toolchains};

use crate::fetch::Fetcher;
pub use crate::fetch::trusts_only;
use crate::kept::Kept;
use crate::programs::Releases;
pub use crate::programs::{GITHUB, GITHUB_API};

/// Where Node's releases are published.
pub const NODE_DIST: &str = "https://nodejs.org/dist";
/// Where package managers are published.
pub const NPM_REGISTRY: &str = "https://registry.npmjs.org";

const MANAGERS: [ManagerTool; 4] =
    [ManagerTool::Pnpm, ManagerTool::Yarn, ManagerTool::YarnBerry, ManagerTool::Bun];

pub struct ServerToolchains {
    kept: Kept,
    /// None: Node only as the server keeps it.
    node_dist: Option<String>,
    registry: String,
    fetcher: Fetcher,
    /// Where Hugo's and Zola's releases come from.
    releases: Releases,
    arch: Arch,
    platform: &'static str,
    /// An x86-64 processor without AVX2, which takes Bun's baseline build.
    baseline: bool,
}

impl std::fmt::Debug for ServerToolchains {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ServerToolchains")
            .field("kept", &self.kept)
            .field("node_dist", &self.node_dist)
            .field("registry", &self.registry)
            .field("releases", &self.releases.downloads)
            .field("platform", &self.platform)
            .finish_non_exhaustive()
    }
}

impl ServerToolchains {
    /// Keeping what it fetches in `root`, Node from the dist at `node_dist` (none: only what the server keeps) and
    /// package managers from the npm registry at `registry`, trusting the root certificates in the PEM file `roots`
    /// in place of Mozilla's when it is given (`SSL_CERT_FILE`).
    pub fn new(
        root: PathBuf,
        node_dist: Option<&str>,
        registry: &str,
        roots: Option<&Path>,
    ) -> Result<Self, ToolchainError> {
        let arch = match std::env::consts::ARCH {
            "x86_64" => Arch::X86_64,
            "aarch64" => Arch::Aarch64,
            other => {
                return Err(ToolchainError::Io(format!(
                    "Weft fetches Node for x86_64 and aarch64 servers, not {other}"
                )));
            }
        };
        let avx2 = std::fs::read_to_string("/proc/cpuinfo")
            .is_ok_and(|cpu| cpu.split_whitespace().any(|flag| flag == "avx2"));
        Ok(Self {
            kept: Kept::new(root),
            node_dist: node_dist.map(|dist| dist.trim_end_matches('/').to_owned()),
            registry: registry.trim_end_matches('/').to_owned(),
            fetcher: Fetcher::new(roots)?,
            releases: Releases::default(),
            arch,
            platform: node_platform(arch),
            baseline: arch == Arch::X86_64 && !avx2,
        })
    }

    /// The same, fetching Hugo's and Zola's releases from `downloads` (GitHub's) and asking `api` (GitHub's API) for
    /// their digests.
    #[must_use]
    pub fn with_github(mut self, downloads: &str, api: &str) -> Self {
        self.releases.downloads = downloads.trim_end_matches('/').to_owned();
        self.releases.api = api.trim_end_matches('/').to_owned();
        self
    }

    /// The same, checking Zola's archives against the sums in `pins` (`<sha256>  <archive>` lines) in place of those
    /// Weft pins: for releases that are not GitHub's own, as a test's are.
    #[must_use]
    pub fn pinning(mut self, pins: &str) -> Self {
        self.releases.pin_only(pins);
        self
    }

    /// nodejs.org's word for this server (`linux-x64`).
    pub const fn platform(&self) -> &'static str {
        self.platform
    }
}

/// A part's tool as a person reads it, from its folder's name.
fn tool_name(folder: &str) -> &str {
    if let Some(program) = SiteProgram::from_program(folder) {
        return program.name();
    }
    MANAGERS.iter().find(|tool| tool.folder() == folder).map_or("Node", |tool| tool.name())
}

impl Toolchains for ServerToolchains {
    fn provide(&self, ask: &ToolchainAsk) -> Result<Provided, ToolchainError> {
        let release = self.choose_node(ask.node.as_ref())?;
        let mut parts = vec![self.node(&release)?];
        let manager = match &ask.manager {
            Some(ask) => {
                let (manager, part) = self.manager(ask)?;
                parts.push(part);
                Some(manager)
            }
            None => None,
        };
        // Where Bun is the package manager, its program runs the app too.
        let bun = match &ask.bun {
            Some(_) if manager.is_some_and(|m| m.tool == ManagerTool::Bun) => None,
            Some(ask) => {
                let (bun, part) = self.manager(ask)?;
                parts.push(part);
                Some(bun.version)
            }
            None => None,
        };
        let program = match ask.program {
            Some(ask) => {
                let (program, part) = self.program(ask)?;
                parts.push(part);
                Some(program)
            }
            None => None,
        };
        Ok(Provided { toolchain: Toolchain { node: release.version, manager, bun, program }, parts })
    }

    fn prune(&self, keep: &[Toolchain], unused_for: Duration) -> Result<Vec<String>, ToolchainError> {
        let kept_by = |tool: &str, version| {
            keep.iter().any(|toolchain| {
                let manager =
                    toolchain.manager.is_some_and(|m| m.tool.folder() == tool && m.version == version);
                let bun = tool == ManagerTool::Bun.folder() && toolchain.bun == Some(version);
                let program = SiteProgram::from_program(tool)
                    .is_some_and(|program| toolchain.program == Some(ProgramVersion { program, version }));
                if tool == "node" { toolchain.node == version } else { manager || bun || program }
            })
        };
        let removed = self.kept.prune(kept_by, unused_for)?;
        Ok(removed.into_iter().map(|(tool, version)| format!("{} {version}", tool_name(&tool))).collect())
    }
}

#[cfg(test)]
#[path = "lib_tests.rs"]
mod tests;
