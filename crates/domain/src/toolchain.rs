//! The runtime a repository builds and runs on (decision 0090): the Node it asks for and its package manager, as a
//! build finds them (`ToolchainAsk`), and the exact versions it ran on (`Toolchain`), which its app, its one-off
//! commands and a rebuild elsewhere run on too.

use std::fmt;

use serde::{Deserialize, Serialize};

use crate::connect::Arch;
use crate::site_program::{ProgramAsk, ProgramVersion};
use crate::version_range::{Range, RangeError, Version};

/// A package manager that does not come with Node (npm does).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ManagerTool {
    Pnpm,
    /// Yarn 1, which hands over to a repository's own `yarnPath`.
    Yarn,
    /// Yarn 2 and later, which `packageManager` names (`yarn@4.5.0`).
    YarnBerry,
    Bun,
}

impl ManagerTool {
    /// The package on the npm registry that holds it; Bun's is one per kind of server.
    pub fn package(self, arch: Arch, baseline: bool) -> String {
        match self {
            Self::Pnpm => "pnpm".to_owned(),
            Self::Yarn => "yarn".to_owned(),
            Self::YarnBerry => "@yarnpkg/cli-dist".to_owned(),
            Self::Bun => {
                let arch = match arch {
                    Arch::X86_64 if baseline => "x64-baseline",
                    Arch::X86_64 => "x64",
                    Arch::Aarch64 => "aarch64",
                };
                format!("@oven/bun-linux-{arch}")
            }
        }
    }

    /// The package holding its program built for this kind of server, where its own package lists one among its
    /// optional dependencies and holds only placeholders for it (pnpm from 12): `@pnpm/exe.linux-x64`. Weft's servers
    /// run glibc's builds.
    pub const fn native(self, arch: Arch) -> Option<&'static str> {
        match (self, arch) {
            (Self::Pnpm, Arch::X86_64) => Some("@pnpm/exe.linux-x64"),
            (Self::Pnpm, Arch::Aarch64) => Some("@pnpm/exe.linux-arm64"),
            (Self::Yarn | Self::YarnBerry | Self::Bun, _) => None,
        }
    }

    /// Its folder under a server's toolchains: `pnpm`, `yarn`, `yarn-berry`, `bun`.
    pub const fn folder(self) -> &'static str {
        match self {
            Self::Pnpm => "pnpm",
            Self::Yarn => "yarn",
            Self::YarnBerry => "yarn-berry",
            Self::Bun => "bun",
        }
    }

    /// As a person writes it.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Pnpm => "pnpm",
            Self::Yarn | Self::YarnBerry => "Yarn",
            Self::Bun => "Bun",
        }
    }

    /// From `packageManager`'s name and version, or the lockfile's name with no version: Yarn 2 and later only when a
    /// version says so.
    pub fn named(name: &str, version: Option<&Version>) -> Option<Self> {
        match name {
            "pnpm" => Some(Self::Pnpm),
            "yarn" if version.is_some_and(|v| v.major >= 2) => Some(Self::YarnBerry),
            "yarn" => Some(Self::Yarn),
            "bun" => Some(Self::Bun),
            _ => None,
        }
    }
}

/// nodejs.org's word for a kind of server, in its archives' names and its index's `files`: `linux-x64`.
pub const fn node_platform(arch: Arch) -> &'static str {
    match arch {
        Arch::X86_64 => "linux-x64",
        Arch::Aarch64 => "linux-arm64",
    }
}

/// Which Node a repository asks for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NodeWanted {
    /// `lts/*`, or one line of releases by its codename (`lts/iron`).
    Lts(Option<String>),
    /// `node`, `latest`, `current`: the newest release.
    Newest,
    Range(Range),
}

/// What a repository says of its Node, and where it said it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NodeAsk {
    pub wanted: NodeWanted,
    /// `engines.node`, `.nvmrc` or `.node-version`.
    pub from: &'static str,
}

impl NodeAsk {
    /// As `.nvmrc` or `engines.node` writes it.
    pub fn parse(text: &str, from: &'static str) -> Result<Self, RangeError> {
        let text = text.trim();
        let lower = text.to_ascii_lowercase();
        let wanted = match lower.as_str() {
            "node" | "latest" | "current" | "stable" => NodeWanted::Newest,
            "lts/*" | "lts" => NodeWanted::Lts(None),
            codename if codename.starts_with("lts/") => {
                NodeWanted::Lts(Some(codename.trim_start_matches("lts/").to_owned()))
            }
            _ => NodeWanted::Range(Range::parse(text)?),
        };
        Ok(Self { wanted, from })
    }

    /// The one release it allows, when it allows exactly one: what a server that keeps it needs to ask nobody about.
    pub fn only(&self) -> Option<Version> {
        match &self.wanted {
            NodeWanted::Range(range) => range.only(),
            NodeWanted::Lts(_) | NodeWanted::Newest => None,
        }
    }

    /// Exactly `version`, as a build that already chose it asks again.
    pub fn exactly(version: Version) -> Self {
        Self { wanted: NodeWanted::Range(Range::exactly(version)), from: "the build" }
    }
}

impl fmt::Display for NodeAsk {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.wanted {
            NodeWanted::Lts(None) => write!(f, "lts/* ({})", self.from),
            NodeWanted::Lts(Some(codename)) => write!(f, "lts/{codename} ({})", self.from),
            NodeWanted::Newest => write!(f, "node ({})", self.from),
            NodeWanted::Range(range) => write!(f, "{range} ({})", self.from),
        }
    }
}

/// One Node release a server could run: its version, and its LTS codename if it is one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NodeRelease {
    pub version: Version,
    pub lts: Option<String>,
}

/// The Node major Weft uses when a project sets no override and the repository asks for none (decision 0090): Node
/// 22 LTS, not whatever the newest LTS line is. Bleeding-edge LTS lines (24+, then 26+) remove APIs production apps
/// still need (`SlowBuffer`, and so on).
pub const DEFAULT_NODE_MAJOR: u64 = 22;

/// The release `ask` chooses among `releases`: the newest LTS release it allows, else the newest it allows; with nothing
/// asked, the newest release of Node 22 LTS (`DEFAULT_NODE_MAJOR`).
pub fn choose_node(releases: &[NodeRelease], ask: Option<&NodeAsk>) -> Result<Version, String> {
    let allowed = |release: &&NodeRelease| match ask.map(|ask| &ask.wanted) {
        None => release.lts.is_some() && release.version.major == DEFAULT_NODE_MAJOR,
        Some(NodeWanted::Lts(None)) => release.lts.is_some(),
        Some(NodeWanted::Lts(Some(codename))) => {
            release.lts.as_deref().is_some_and(|lts| lts.eq_ignore_ascii_case(codename))
        }
        Some(NodeWanted::Newest) => true,
        Some(NodeWanted::Range(range)) => range.matches(&release.version),
    };
    let candidates: Vec<&NodeRelease> = releases.iter().filter(allowed).collect();
    let newest_lts = candidates.iter().filter(|r| r.lts.is_some()).map(|r| r.version).max();
    let newest = || candidates.iter().map(|r| r.version).max();
    newest_lts.or_else(newest).ok_or_else(|| match ask {
        Some(ask) => format!("No Node release matches {ask}"),
        None => format!("No Node {DEFAULT_NODE_MAJOR} LTS release is published"),
    })
}

/// What a repository asks for its package manager.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ManagerAsk {
    pub tool: ManagerTool,
    /// From `packageManager`; none: the newest release of `major`, else the registry's `latest`.
    pub version: Option<Version>,
    /// The major release a repository's lockfile asks for when nothing names a version (pnpm's `lockfileVersion`):
    /// its newest release is the one fetched, as Vercel chooses it.
    pub major: Option<u64>,
    /// The hash `packageManager` carries after a `+` (`sha512.<hex>`), which the package must match.
    pub hash: Option<String>,
}

impl ManagerAsk {
    /// From `packageManager` (`pnpm@9.15.0+sha512.abc…`): none for npm, or a value with no version Weft reads.
    pub fn from_package_manager(field: &str) -> Option<Self> {
        let (name, rest) = field.split_once('@')?;
        let (version, hash) = match rest.split_once('+') {
            Some((version, hash)) => (version, Some(hash.to_owned())),
            None => (rest, None),
        };
        let version = Version::parse(version)?;
        Some(Self {
            tool: ManagerTool::named(name, Some(&version))?,
            version: Some(version),
            major: None,
            hash,
        })
    }

    /// `tool` at the registry's `latest`.
    pub const fn latest(tool: ManagerTool) -> Self {
        Self { tool, version: None, major: None, hash: None }
    }

    /// The newest release of `tool`'s `major` line.
    pub const fn newest_of(tool: ManagerTool, major: u64) -> Self {
        Self { tool, version: None, major: Some(major), hash: None }
    }

    /// What is fetched, in words: `pnpm 9.15.0`, `pnpm 10`, or `pnpm`.
    pub fn wanted(&self) -> String {
        match (self.version, self.major) {
            (Some(version), _) => format!("{} {version}", self.tool.name()),
            (None, Some(major)) => format!("{} {major}", self.tool.name()),
            (None, None) => self.tool.name().to_owned(),
        }
    }
}

/// The pnpm major a `pnpm-lock.yaml` of this `lockfileVersion` asks for, as Vercel chooses it for a project made since
/// 27 February 2025: 5.3 pnpm 6, 5.4 pnpm 7, 6.0 and 6.1 pnpm 8, 7.0 pnpm 9, and 9.0, which pnpm 9 to 12 all write,
/// pnpm 10. None for a version Vercel does not read: the newest pnpm then.
pub fn pnpm_for_lockfile(lockfile_version: &str) -> Option<u64> {
    match lockfile_version.trim().trim_matches(['\'', '"']) {
        "5.3" => Some(6),
        "5.4" => Some(7),
        "6" | "6.0" | "6.1" => Some(8),
        "7" | "7.0" => Some(9),
        "9" | "9.0" => Some(10),
        _ => None,
    }
}

/// The package manager a shell command runs first, by the program each of its steps starts with, past any
/// `NAME=value` and an `env`, `exec`, `time` or `command` before it: `cd ../.. && pnpm install` runs pnpm. None for
/// npm, which comes with Node, and for a command that runs no manager.
pub fn called_manager(command: &str) -> Option<ManagerTool> {
    command
        .split(['&', '|', ';', '\n', '(', ')', '`'])
        .filter_map(|step| {
            let mut words = step.split_whitespace();
            words.find(|word| !word.contains('=') && !matches!(*word, "env" | "exec" | "time" | "command"))
        })
        .find_map(|program| match program.rsplit('/').next().unwrap_or(program) {
            "pnpm" | "pnpx" | "pn" | "pnx" => Some(ManagerTool::Pnpm),
            "yarn" | "yarnpkg" => Some(ManagerTool::Yarn),
            "bun" | "bunx" => Some(ManagerTool::Bun),
            _ => None,
        })
}

/// What a repository asks of its runtime, as its build finds it: none for one with no `package.json`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ToolchainAsk {
    /// None: Node 22 LTS (`DEFAULT_NODE_MAJOR`), not the newest LTS line.
    pub node: Option<NodeAsk>,
    /// None: npm, which comes with Node.
    pub manager: Option<ManagerAsk>,
    /// Bun, for an app that runs on it beside another package manager (`vercel.json`'s `bunVersion`):
    /// none where Bun is the package manager, whose program runs the app. Its `tool` is Bun.
    pub bun: Option<ManagerAsk>,
    /// A program the site builds with that is not a Node package: Hugo or Zola (decision 0157).
    pub program: Option<ProgramAsk>,
}

/// The package manager a build ran with, at its version.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ManagerVersion {
    pub tool: ManagerTool,
    pub version: Version,
}

/// The exact runtime a build ran on: what its app, its one-off commands and its rebuilds run on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Toolchain {
    pub node: Version,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub manager: Option<ManagerVersion>,
    /// The Bun its app runs on beside a package manager that is not Bun (`vercel.json`'s `bunVersion`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bun: Option<Version>,
    /// The Hugo or Zola its build ran with (decision 0157).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub program: Option<ProgramVersion>,
}

impl Toolchain {
    /// Asks for exactly this toolchain again.
    pub fn ask(&self) -> ToolchainAsk {
        ToolchainAsk {
            node: Some(NodeAsk::exactly(self.node)),
            manager: self
                .manager
                .map(|m| ManagerAsk { version: Some(m.version), ..ManagerAsk::latest(m.tool) }),
            bun: self
                .bun
                .map(|version| ManagerAsk { version: Some(version), ..ManagerAsk::latest(ManagerTool::Bun) }),
            program: self.program.map(ProgramVersion::ask),
        }
    }
}

/// `Node 22.11.0 with pnpm 9.15.0`, or `with npm` when it is Node's own, `and Bun 1.3.4` for an app that runs on Bun
/// beside them, and `and Zola 0.19.1` for a site built with a program that is not a Node package.
impl fmt::Display for Toolchain {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Node {} with ", self.node)?;
        match self.manager {
            Some(manager) => write!(f, "{} {}", manager.tool.name(), manager.version)?,
            None => f.write_str("npm")?,
        }
        if let Some(bun) = self.bun {
            write!(f, " and Bun {bun}")?;
        }
        match self.program {
            Some(program) => write!(f, " and {program}"),
            None => Ok(()),
        }
    }
}

#[cfg(test)]
#[path = "toolchain_tests.rs"]
mod tests;
