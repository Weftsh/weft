//! Toolchains in memory: what is published is the list it is given, what the server keeps is a set of parts with when
//! each was last provided, by a clock that moves only when a test moves it, and each part's folder is a path under
//! the root it is given, never written.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use weft_domain::{
    ManagerAsk, ManagerTool, ManagerVersion, NodeRelease, Toolchain, ToolchainAsk, Version, choose_node,
};
use weft_ports::{Clock, Provided, ToolchainError, ToolchainPart, Toolchains};

use crate::{ManualClock, lock};

/// A part as the fake keeps it: Node (no tool) or a package manager, at a version.
type Part = (Option<ManagerTool>, Version);

pub struct MemoryToolchains {
    root: PathBuf,
    node: Vec<NodeRelease>,
    managers: Vec<ManagerVersion>,
    tampered: Vec<Version>,
    clock: Arc<dyn Clock>,
    /// Each kept part, with when it was last provided (milliseconds).
    kept: Mutex<BTreeMap<Part, u64>>,
}

impl MemoryToolchains {
    /// Publishing `node` and `managers` (each tool's latest last), and keeping nothing; folders go under `root`.
    pub fn new(root: PathBuf, node: Vec<NodeRelease>, managers: Vec<ManagerVersion>) -> Self {
        let clock = Arc::new(ManualClock::default());
        Self { root, node, managers, tampered: Vec::new(), clock, kept: Mutex::default() }
    }

    /// The same, with Node `version`'s archive changed after its sums were published.
    #[must_use]
    pub fn tampered(mut self, version: Version) -> Self {
        self.tampered.push(version);
        self
    }

    /// Telling time by `clock`, for pruning.
    #[must_use]
    pub fn with_clock(mut self, clock: Arc<dyn Clock>) -> Self {
        self.clock = clock;
        self
    }

    /// The parts it keeps, as a person reads them.
    pub fn kept(&self) -> Vec<String> {
        lock(&self.kept).keys().map(|part| name(*part)).collect()
    }

    fn folder(&self, (tool, version): Part) -> PathBuf {
        self.root.join(tool.map_or("node", ManagerTool::folder)).join(version.to_string())
    }

    /// The part, kept now if it was not, and whether it was fetched for it.
    fn take(&self, part: Part) -> ToolchainPart {
        let now = self.clock.now().as_millis();
        let fetched = lock(&self.kept).insert(part, now).is_none();
        let fetched_from =
            fetched.then(|| if part.0.is_none() { "nodejs.org" } else { "registry.npmjs.org" });
        ToolchainPart {
            name: name(part),
            folder: self.folder(part),
            fetched_from: fetched_from.map(str::to_owned),
        }
    }

    fn manager(&self, ask: &ManagerAsk) -> Result<ManagerVersion, ToolchainError> {
        let published = self.managers.iter().filter(|m| m.tool == ask.tool);
        let found = match (ask.version, ask.major) {
            (Some(version), _) => published.clone().find(|m| m.version == version),
            (None, Some(major)) => {
                published.clone().filter(|m| m.version.major == major).max_by_key(|m| m.version)
            }
            (None, None) => published.clone().next_back(),
        };
        let wanted = ask.wanted();
        let found =
            found.copied().ok_or_else(|| ToolchainError::NoMatch(format!("{wanted} is not published")))?;
        match &ask.hash {
            Some(hash) if *hash != format!("sha512.{}-{}", found.tool.folder(), found.version) => {
                Err(ToolchainError::Mismatch {
                    what: format!("{}-{}.tgz", found.tool.folder(), found.version),
                    against: "packageManager's hash".to_owned(),
                })
            }
            _ => Ok(found),
        }
    }
}

impl std::fmt::Debug for MemoryToolchains {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MemoryToolchains")
            .field("root", &self.root)
            .field("kept", &self.kept())
            .finish_non_exhaustive()
    }
}

fn name((tool, version): Part) -> String {
    match tool {
        None => format!("Node {version}"),
        Some(tool) => format!("{} {version}", tool.name()),
    }
}

impl Toolchains for MemoryToolchains {
    fn provide(&self, ask: &ToolchainAsk) -> Result<Provided, ToolchainError> {
        let node = choose_node(&self.node, ask.node.as_ref()).map_err(ToolchainError::NoMatch)?;
        let kept = lock(&self.kept).contains_key(&(None, node));
        if self.tampered.contains(&node) && !kept {
            let what = format!("node-v{node}-linux-x64.tar.gz");
            return Err(ToolchainError::Mismatch { what, against: "SHASUMS256.txt".to_owned() });
        }
        let manager = ask.manager.as_ref().map(|ask| self.manager(ask)).transpose()?;
        // Where Bun is the package manager, its program runs the app too.
        let bun = match &ask.bun {
            Some(_) if manager.is_some_and(|m| m.tool == ManagerTool::Bun) => None,
            bun => bun.as_ref().map(|ask| self.manager(ask)).transpose()?,
        };
        let mut parts = vec![self.take((None, node))];
        parts.extend([manager, bun].into_iter().flatten().map(|m| self.take((Some(m.tool), m.version))));
        Ok(Provided { toolchain: Toolchain { node, manager, bun: bun.map(|bun| bun.version) }, parts })
    }

    fn prune(&self, keep: &[Toolchain], unused_for: Duration) -> Result<Vec<String>, ToolchainError> {
        let now = self.clock.now().as_millis();
        let unused_for = u64::try_from(unused_for.as_millis()).unwrap_or(u64::MAX);
        let kept_by = |part: &Part| {
            keep.iter().any(|t| match part.0 {
                None => t.node == part.1,
                Some(tool) => {
                    t.manager == Some(ManagerVersion { tool, version: part.1 })
                        || (tool == ManagerTool::Bun && t.bun == Some(part.1))
                }
            })
        };
        let mut kept = lock(&self.kept);
        let gone: Vec<Part> = kept
            .iter()
            .filter(|(part, used)| !kept_by(part) && now.saturating_sub(**used) >= unused_for)
            .map(|(part, _)| *part)
            .collect();
        for part in &gone {
            kept.remove(part);
        }
        Ok(gone.into_iter().map(name).collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use weft_testkit::toolchains::Published;

    fn make(published: &Published) -> (MemoryToolchains, ()) {
        let mut fake =
            MemoryToolchains::new("/kept".into(), published.node.clone(), published.managers.clone());
        for version in &published.tampered {
            fake = fake.tampered(*version);
        }
        (fake, ())
    }

    weft_testkit::toolchains_contract!(make);

    #[test]
    fn prunes_only_what_went_unused_for_as_long_as_it_is_told() {
        let clock = Arc::new(ManualClock::at(0));
        let (fake, ()) = make(&Published::usual());
        let fake = fake.with_clock(clock.clone());
        fake.provide(&ToolchainAsk { node: None, manager: None, bun: None }).unwrap();
        let month = Duration::from_secs(30 * 86_400);
        clock.advance(month - Duration::from_secs(1));
        assert!(fake.prune(&[], month).unwrap().is_empty());
        clock.advance(Duration::from_secs(1));
        assert_eq!(fake.prune(&[], month).unwrap(), ["Node 22.11.0"]);
        assert!(fake.kept().is_empty());
    }
}
