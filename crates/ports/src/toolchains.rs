//! The runtime a build runs on, from Weft rather than the server (decision 0090): the Node a repository asks for and
//! its package manager, each checked against what its publisher published (nodejs.org's `SHASUMS256.txt`, the npm
//! registry's integrity and `packageManager`'s hash), kept on the server, and handed to a build's commands and an
//! app's processes as folders whose `bin` comes first on their `PATH`.

use std::path::PathBuf;
use std::time::Duration;

use weft_domain::{Toolchain, ToolchainAsk};

/// One part of a toolchain on the server: Node, or a package manager.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolchainPart {
    /// As a person reads it: `Node 22.11.0`, `pnpm 9.15.0`.
    pub name: String,
    /// The folder that holds it, its programs in `bin`.
    pub folder: PathBuf,
    /// Where it was fetched from just now (`nodejs.org`); none: the server kept it from before.
    pub fetched_from: Option<String>,
}

/// A toolchain on the server, ready for a command.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Provided {
    pub toolchain: Toolchain,
    /// Node first, then its package manager.
    pub parts: Vec<ToolchainPart>,
}

impl Provided {
    /// The folders a command sees, in the order their `bin`s go on its `PATH`: the package manager before Node, so it
    /// wins over any shim Node brings.
    pub fn folders(&self) -> Vec<PathBuf> {
        self.parts.iter().rev().map(|part| part.folder.clone()).collect()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ToolchainError {
    /// Nothing published is what the repository asks for: `No Node release matches 15.99 (engines.node)`.
    #[error("{0}")]
    NoMatch(String),
    /// A download is not what its publisher published, so nothing of it is kept.
    #[error("{what} does not match {against}")]
    Mismatch { what: String, against: String },
    #[error("could not fetch {what}: {why}")]
    Fetch { what: String, why: String },
    #[error("{0}")]
    Io(String),
}

pub trait Toolchains: Send + Sync {
    /// The toolchain `ask` asks for, fetching and checking what the server does not keep: the Node release
    /// `weft_domain::choose_node` chooses among those published, and the package manager at the version asked, or its
    /// latest. When what is published cannot be read, a release the server keeps that the ask allows will do.
    fn provide(&self, ask: &ToolchainAsk) -> Result<Provided, ToolchainError>;

    /// Removes each part nothing has been provided with for `unused_for`, but those of `keep` (what the server's apps
    /// run on): the parts removed, as a person reads them.
    fn prune(&self, keep: &[Toolchain], unused_for: Duration) -> Result<Vec<String>, ToolchainError>;
}
