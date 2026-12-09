//! Toolchains in memory: what is published is the list it is given, what the server keeps is a set of parts with when
//! each was last provided, by a clock that moves only when a test moves it, and each part's folder is a path under
//! the root it is given, never written.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use weft_domain::connect::Arch;
use weft_domain::{
    ManagerAsk, ManagerTool, ManagerVersion, NodeRelease, ProgramAsk, ProgramVersion, SiteProgram, Toolchain,
    ToolchainAsk, Version, choose_node,
};
use weft_ports::{Clock, Provided, ToolchainError, ToolchainPart, Toolchains};

use crate::{ManualClock, lock};

/// What a part is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Tool {
    Node,
    Manager(ManagerTool),
    Program(SiteProgram),
}

/// A part as the fake keeps it: a tool at a version.
type Part = (Tool, Version);

/// A site program's release as GitHub publishes it.
#[derive(Debug, Clone)]
struct Release {
    release: ProgramVersion,
    /// What checks its archive (`hugo_0.58.2_checksums.txt`, `GitHub's digest`); none: nothing does.
    checked_by: Option<String>,
    /// Its archive changed after that was taken.
    tampered: bool,
}

pub struct MemoryToolchains {
    root: PathBuf,
    node: Vec<NodeRelease>,
    managers: Vec<ManagerVersion>,
    tampered: Vec<Version>,
    programs: Vec<Release>,
    clock: Arc<dyn Clock>,
    /// Each kept part, with when it was last provided (milliseconds).
    kept: Mutex<BTreeMap<Part, u64>>,
}

impl MemoryToolchains {
    /// Publishing `node` and `managers` (each tool's latest last), and keeping nothing; folders go under `root`.
    pub fn new(root: PathBuf, node: Vec<NodeRelease>, managers: Vec<ManagerVersion>) -> Self {
        let clock = Arc::new(ManualClock::default());
        Self {
            root,
            node,
            managers,
            tampered: Vec::new(),
            programs: Vec::new(),
            clock,
            kept: Mutex::default(),
        }
    }

    /// The same, publishing a site program's `release`, its archive checked by `checked_by` (none: nothing checks
    /// it), and changed after that was taken when `tampered`.
    #[must_use]
    pub fn with_program(
        mut self,
        release: ProgramVersion,
        checked_by: Option<String>,
        tampered: bool,
    ) -> Self {
        self.programs.push(Release { release, checked_by, tampered });
        self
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
        let folder = match tool {
            Tool::Node => "node",
            Tool::Manager(tool) => tool.folder(),
            Tool::Program(program) => program.program(),
        };
        self.root.join(folder).join(version.to_string())
    }

    /// The part, kept now if it was not, and whether it was fetched for it.
    fn take(&self, part: Part) -> ToolchainPart {
        let now = self.clock.now().as_millis();
        let fetched = lock(&self.kept).insert(part, now).is_none();
        let fetched_from = fetched.then_some(match part.0 {
            Tool::Node => "nodejs.org",
            Tool::Manager(_) => "registry.npmjs.org",
            Tool::Program(_) => "github.com",
        });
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

    /// The site program `ask` asks for, at its version or Vercel's default, as GitHub publishes it.
    fn program(&self, ask: ProgramAsk) -> Result<ProgramVersion, ToolchainError> {
        let release = ProgramVersion {
            program: ask.program,
            version: ask.version.unwrap_or(ask.program.vercel_default()),
        };
        let published = self.programs.iter().find(|published| published.release == release);
        let published =
            published.ok_or_else(|| ToolchainError::NoMatch(format!("{release} is not published")))?;
        if lock(&self.kept).contains_key(&(Tool::Program(release.program), release.version)) {
            return Ok(release);
        }
        let archive = release.program.archives(release.version, Arch::X86_64).swap_remove(0);
        match &published.checked_by {
            None => Err(ToolchainError::Unchecked(format!(
                "{release} cannot be checked: GitHub keeps no digest of {archive} and Weft pins no sum of it"
            ))),
            Some(against) if published.tampered => {
                Err(ToolchainError::Mismatch { what: archive, against: against.clone() })
            }
            Some(_) => Ok(release),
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
        Tool::Node => format!("Node {version}"),
        Tool::Manager(tool) => format!("{} {version}", tool.name()),
        Tool::Program(program) => format!("{} {version}", program.name()),
    }
}

impl Toolchains for MemoryToolchains {
    fn provide(&self, ask: &ToolchainAsk) -> Result<Provided, ToolchainError> {
        let node = choose_node(&self.node, ask.node.as_ref()).map_err(ToolchainError::NoMatch)?;
        let kept = lock(&self.kept).contains_key(&(Tool::Node, node));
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
        let program = ask.program.map(|ask| self.program(ask)).transpose()?;
        let mut parts = vec![self.take((Tool::Node, node))];
        parts.extend(
            [manager, bun].into_iter().flatten().map(|m| self.take((Tool::Manager(m.tool), m.version))),
        );
        parts.extend(program.map(|p| self.take((Tool::Program(p.program), p.version))));
        let toolchain = Toolchain { node, manager, bun: bun.map(|bun| bun.version), program };
        Ok(Provided { toolchain, parts })
    }

    fn prune(&self, keep: &[Toolchain], unused_for: Duration) -> Result<Vec<String>, ToolchainError> {
        let now = self.clock.now().as_millis();
        let unused_for = u64::try_from(unused_for.as_millis()).unwrap_or(u64::MAX);
        let kept_by = |part: &Part| {
            keep.iter().any(|t| match part.0 {
                Tool::Node => t.node == part.1,
                Tool::Manager(tool) => {
                    t.manager == Some(ManagerVersion { tool, version: part.1 })
                        || (tool == ManagerTool::Bun && t.bun == Some(part.1))
                }
                Tool::Program(program) => t.program == Some(ProgramVersion { program, version: part.1 }),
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
    use weft_testkit::toolchains::{ProgramCheck, Published};

    fn make(published: &Published) -> (MemoryToolchains, ()) {
        let mut fake =
            MemoryToolchains::new("/kept".into(), published.node.clone(), published.managers.clone());
        for version in &published.tampered {
            fake = fake.tampered(*version);
        }
        for program in &published.programs {
            let checked_by = match program.check {
                ProgramCheck::Sums => Some(format!("hugo_{}_checksums.txt", program.release.version)),
                ProgramCheck::Digest => Some("GitHub's digest".to_owned()),
                ProgramCheck::Pin => Some("the sum Weft pins".to_owned()),
                ProgramCheck::Nothing => None,
            };
            fake = fake.with_program(program.release, checked_by, program.tampered);
        }
        (fake, ())
    }

    weft_testkit::toolchains_contract!(make);

    #[test]
    fn prunes_only_what_went_unused_for_as_long_as_it_is_told() {
        let clock = Arc::new(ManualClock::at(0));
        let (fake, ()) = make(&Published::usual());
        let fake = fake.with_clock(clock.clone());
        fake.provide(&ToolchainAsk { node: None, manager: None, bun: None, program: None }).unwrap();
        let month = Duration::from_secs(30 * 86_400);
        clock.advance(month - Duration::from_secs(1));
        assert!(fake.prune(&[], month).unwrap().is_empty());
        clock.advance(Duration::from_secs(1));
        assert_eq!(fake.prune(&[], month).unwrap(), ["Node 22.11.0"]);
        assert!(fake.kept().is_empty());
    }
}
