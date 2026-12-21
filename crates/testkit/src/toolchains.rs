//! The `Toolchains` contract: `weft_testkit::toolchains_contract!(make)`, where `make` is a function from what is
//! published (`&Published`) to a pair of the toolchains, which keep nothing yet, and anything that must live as long
//! as they do (their folders, a stand-in of what is published).

use std::time::Duration;

use weft_domain::{
    ManagerAsk, ManagerTool, ManagerVersion, NodeAsk, NodeRelease, ProgramVersion, SiteProgram, Toolchain,
    ToolchainAsk, Version,
};
use weft_ports::{Provided, ToolchainError, Toolchains};

pub use crate::toolchains_programs::*;

/// What nodejs.org and the npm registry publish, as a case needs it.
#[derive(Debug, Clone)]
pub struct Published {
    pub node: Vec<NodeRelease>,
    /// Each package manager's releases, its latest last.
    pub managers: Vec<ManagerVersion>,
    /// Node releases whose archive was changed after their sums were published.
    pub tampered: Vec<Version>,
    /// Hugo's and Zola's releases on GitHub (decision 0157).
    pub programs: Vec<PublishedProgram>,
}

/// A Hugo or Zola release as GitHub publishes it, and what can check its archive.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PublishedProgram {
    pub release: ProgramVersion,
    pub check: ProgramCheck,
    /// Its archive was changed after what checks it was taken.
    pub tampered: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProgramCheck {
    /// The sums its release publishes: Hugo's `hugo_<version>_checksums.txt`.
    Sums,
    /// The digest GitHub keeps of each release asset.
    Digest,
    /// A sum Weft pins, for a release older than GitHub's digests.
    Pin,
    /// Neither: a release older than GitHub's digests that Weft pins no sum of.
    Nothing,
}

impl Published {
    /// Node 20.18.1 (LTS, Iron), 22.11.0 (LTS, Jod) and 23.3.0; pnpm 8.15.9, 9.14.4 and 9.15.0; Yarn 1.22.22; Bun
    /// 1.2.23 and 1.3.4; Hugo 0.58.2 and 0.139.0 with their sums; Zola 0.13.0 and 0.19.1, which Weft pins, 0.21.0,
    /// which GitHub keeps a digest of, and 0.4.0, which nothing checks.
    pub fn usual() -> Self {
        let release = |version, lts: Option<&str>| NodeRelease { version, lts: lts.map(str::to_owned) };
        let manager = |tool, version| ManagerVersion { tool, version };
        Self {
            node: vec![
                release(Version::new(20, 18, 1), Some("Iron")),
                release(Version::new(22, 11, 0), Some("Jod")),
                release(Version::new(23, 3, 0), None),
            ],
            managers: vec![
                manager(ManagerTool::Pnpm, Version::new(8, 15, 9)),
                manager(ManagerTool::Pnpm, Version::new(9, 14, 4)),
                manager(ManagerTool::Pnpm, Version::new(9, 15, 0)),
                manager(ManagerTool::Yarn, Version::new(1, 22, 22)),
                manager(ManagerTool::Bun, Version::new(1, 2, 23)),
                manager(ManagerTool::Bun, Version::new(1, 3, 4)),
            ],
            tampered: Vec::new(),
            programs: vec![
                program(SiteProgram::Hugo, Version::new(0, 58, 2), ProgramCheck::Sums),
                program(SiteProgram::Hugo, Version::new(0, 139, 0), ProgramCheck::Sums),
                program(SiteProgram::Zola, Version::new(0, 13, 0), ProgramCheck::Pin),
                program(SiteProgram::Zola, Version::new(0, 19, 1), ProgramCheck::Pin),
                program(SiteProgram::Zola, Version::new(0, 21, 0), ProgramCheck::Digest),
                program(SiteProgram::Zola, Version::new(0, 4, 0), ProgramCheck::Nothing),
            ],
        }
    }

    /// The same, with each program release's archive changed after what checks it was taken.
    #[must_use]
    pub fn programs_tampered(mut self) -> Self {
        for program in &mut self.programs {
            program.tampered = true;
        }
        self
    }
}

const fn program(program: SiteProgram, version: Version, check: ProgramCheck) -> PublishedProgram {
    PublishedProgram { release: ProgramVersion { program, version }, check, tampered: false }
}

pub(crate) fn node(text: &str) -> ToolchainAsk {
    ToolchainAsk {
        node: Some(NodeAsk::parse(text, "engines.node").unwrap()),
        manager: None,
        bun: None,
        program: None,
    }
}

pub(crate) fn nothing() -> ToolchainAsk {
    ToolchainAsk { node: None, manager: None, bun: None, program: None }
}

fn manager(tool: ManagerTool, version: Option<Version>, hash: Option<&str>) -> ToolchainAsk {
    ToolchainAsk {
        node: None,
        manager: Some(ManagerAsk { tool, version, major: None, hash: hash.map(str::to_owned) }),
        bun: None,
        program: None,
    }
}

pub(crate) fn names(provided: &Provided) -> Vec<&str> {
    provided.parts.iter().map(|part| part.name.as_str()).collect()
}

pub fn provides_the_newest_lts_node_with_npm_when_nothing_is_asked(toolchains: &impl Toolchains) {
    // Unpinned asks resolve to Node 22 LTS (`DEFAULT_NODE_MAJOR`), not a newer LTS line.
    let provided = toolchains.provide(&nothing()).unwrap();
    assert_eq!(
        provided.toolchain,
        Toolchain { node: Version::new(22, 11, 0), manager: None, bun: None, program: None }
    );
    assert_eq!(names(&provided), ["Node 22.11.0"]);
    assert!(provided.parts[0].fetched_from.is_some(), "{provided:?}");
    assert!(provided.parts[0].folder.is_absolute(), "{provided:?}");
}

pub fn provides_the_newest_release_a_range_allows(toolchains: &impl Toolchains) {
    assert_eq!(toolchains.provide(&node("20.x")).unwrap().toolchain.node, Version::new(20, 18, 1));
    assert_eq!(toolchains.provide(&node(">=22")).unwrap().toolchain.node, Version::new(22, 11, 0));
    assert_eq!(toolchains.provide(&node("23")).unwrap().toolchain.node, Version::new(23, 3, 0));
}

pub fn provides_the_package_manager_at_the_version_asked_or_its_latest(toolchains: &impl Toolchains) {
    let pinned = toolchains.provide(&manager(ManagerTool::Pnpm, Some(Version::new(9, 14, 4)), None)).unwrap();
    let pnpm = ManagerVersion { tool: ManagerTool::Pnpm, version: Version::new(9, 14, 4) };
    assert_eq!(pinned.toolchain.manager, Some(pnpm));
    assert_eq!(names(&pinned), ["Node 22.11.0", "pnpm 9.14.4"]);
    assert_eq!(pinned.folders().first(), pinned.parts.get(1).map(|part| &part.folder));
    let latest = toolchains.provide(&manager(ManagerTool::Yarn, None, None)).unwrap();
    let yarn = ManagerVersion { tool: ManagerTool::Yarn, version: Version::new(1, 22, 22) };
    assert_eq!(latest.toolchain.manager, Some(yarn));
}

pub fn provides_the_newest_release_of_the_major_asked(toolchains: &impl Toolchains) {
    let line = |major| ToolchainAsk {
        node: None,
        manager: Some(ManagerAsk::newest_of(ManagerTool::Pnpm, major)),
        bun: None,
        program: None,
    };
    let eight = toolchains.provide(&line(8)).unwrap();
    assert_eq!(
        eight.toolchain.manager,
        Some(ManagerVersion { tool: ManagerTool::Pnpm, version: Version::new(8, 15, 9) })
    );
    assert_eq!(names(&eight), ["Node 22.11.0", "pnpm 8.15.9"]);
    let nine = toolchains.provide(&line(9)).unwrap();
    assert_eq!(
        nine.toolchain.manager,
        Some(ManagerVersion { tool: ManagerTool::Pnpm, version: Version::new(9, 15, 0) })
    );
    let never = toolchains.provide(&line(3)).unwrap_err();
    assert_eq!(never, ToolchainError::NoMatch("pnpm 3 is not published".to_owned()));
}

pub fn keeps_what_it_fetched_for_the_next_build(toolchains: &impl Toolchains) {
    let ask = manager(ManagerTool::Pnpm, None, None);
    let first = toolchains.provide(&ask).unwrap();
    assert!(first.parts.iter().all(|part| part.fetched_from.is_some()), "{first:?}");
    let again = toolchains.provide(&ask).unwrap();
    assert_eq!(again.toolchain, first.toolchain);
    assert!(again.parts.iter().all(|part| part.fetched_from.is_none()), "{again:?}");
    assert_eq!(again.folders(), first.folders());
}

pub fn provides_exactly_a_toolchain_a_build_ran_on(toolchains: &impl Toolchains) {
    let pnpm = ManagerVersion { tool: ManagerTool::Pnpm, version: Version::new(9, 15, 0) };
    let ran = Toolchain { node: Version::new(20, 18, 1), manager: Some(pnpm), bun: None, program: None };
    assert_eq!(toolchains.provide(&ran.ask()).unwrap().toolchain, ran);
}

/// For an app that runs on Bun beside another package manager: both, and Bun not twice where it is the
/// package manager already.
pub fn provides_bun_beside_the_package_manager_for_an_app_that_runs_on_it(toolchains: &impl Toolchains) {
    let bun = || Some(ManagerAsk::newest_of(ManagerTool::Bun, 1));
    let provided =
        toolchains.provide(&ToolchainAsk { bun: bun(), ..manager(ManagerTool::Pnpm, None, None) }).unwrap();
    assert_eq!(names(&provided), ["Node 22.11.0", "pnpm 9.15.0", "Bun 1.3.4"]);
    let pnpm = ManagerVersion { tool: ManagerTool::Pnpm, version: Version::new(9, 15, 0) };
    let ran = Toolchain {
        node: Version::new(22, 11, 0),
        manager: Some(pnpm),
        bun: Some(Version::new(1, 3, 4)),
        program: None,
    };
    assert_eq!(provided.toolchain, ran);
    assert_eq!(provided.folders().len(), 3);
    assert_eq!(toolchains.provide(&ran.ask()).unwrap().toolchain, ran);
    let once =
        toolchains.provide(&ToolchainAsk { bun: bun(), ..manager(ManagerTool::Bun, None, None) }).unwrap();
    assert_eq!(names(&once), ["Node 22.11.0", "Bun 1.3.4"]);
    assert_eq!(once.toolchain.bun, None);
    assert!(
        toolchains.prune(&[ran], Duration::ZERO).unwrap().is_empty(),
        "Bun was kept for the app that runs on it"
    );
    let mut removed = toolchains.prune(&[], Duration::ZERO).unwrap();
    removed.sort();
    assert_eq!(removed, ["Bun 1.3.4", "Node 22.11.0", "pnpm 9.15.0"]);
}

pub fn says_what_was_asked_when_no_release_matches(toolchains: &impl Toolchains) {
    let refused = toolchains.provide(&node("15.99")).unwrap_err();
    assert_eq!(refused, ToolchainError::NoMatch("No Node release matches 15.99 (engines.node)".to_owned()));
    let never =
        toolchains.provide(&manager(ManagerTool::Pnpm, Some(Version::new(1, 0, 0)), None)).unwrap_err();
    assert_eq!(never, ToolchainError::NoMatch("pnpm 1.0.0 is not published".to_owned()));
}

pub fn refuses_a_package_manager_whose_hash_is_not_the_one_asked(toolchains: &impl Toolchains) {
    let hash = format!("sha512.{}", "0".repeat(128));
    let ask = manager(ManagerTool::Pnpm, Some(Version::new(9, 15, 0)), Some(&hash));
    let refused = toolchains.provide(&ask).unwrap_err();
    assert!(
        matches!(&refused, ToolchainError::Mismatch { what, .. } if what.contains("pnpm")),
        "{refused:?}"
    );
    assert!(refused.to_string().contains("does not match packageManager's hash"), "{refused}");
}

pub fn prunes_what_nothing_used_but_what_apps_run_on(toolchains: &impl Toolchains) {
    let old = toolchains.provide(&node("20")).unwrap();
    let running = toolchains.provide(&nothing()).unwrap();
    let removed = toolchains.prune(&[running.toolchain], Duration::ZERO).unwrap();
    assert_eq!(removed, ["Node 20.18.1"]);
    assert!(toolchains.provide(&nothing()).unwrap().parts.iter().all(|part| part.fetched_from.is_none()));
    let back = toolchains.provide(&node("20")).unwrap();
    assert_eq!(back.toolchain, old.toolchain);
    assert!(back.parts[0].fetched_from.is_some(), "{back:?}");
    assert!(toolchains.prune(&[], Duration::from_secs(86_400)).unwrap().is_empty());
}

/// Run with what is published changed: Node 22.11.0's archive no longer matches its sums.
pub fn refuses_and_keeps_nothing_of_an_archive_that_does_not_match_its_sums(toolchains: &impl Toolchains) {
    for _ in 0..2 {
        let refused = toolchains.provide(&nothing()).unwrap_err();
        let said = refused.to_string();
        assert!(said.starts_with("node-v22.11.0-linux-"), "{said}");
        assert!(said.ends_with("does not match SHASUMS256.txt"), "{said}");
    }
    assert_eq!(toolchains.provide(&node("20")).unwrap().toolchain.node, Version::new(20, 18, 1));
}

#[macro_export]
macro_rules! toolchains_contract {
    ($make:expr) => {
        mod toolchains_contract {
            #[allow(unused_imports)]
            use super::*;

            $crate::__toolchains_cases!($make;
                provides_the_newest_lts_node_with_npm_when_nothing_is_asked,
                provides_the_newest_release_a_range_allows,
                provides_the_package_manager_at_the_version_asked_or_its_latest,
                provides_the_newest_release_of_the_major_asked,
                keeps_what_it_fetched_for_the_next_build,
                provides_exactly_a_toolchain_a_build_ran_on,
                provides_bun_beside_the_package_manager_for_an_app_that_runs_on_it,
                says_what_was_asked_when_no_release_matches,
                refuses_a_package_manager_whose_hash_is_not_the_one_asked,
                prunes_what_nothing_used_but_what_apps_run_on,
                provides_hugo_at_vercels_default_or_the_version_asked,
                provides_zola_checked_by_githubs_digest_or_a_pin,
                refuses_a_program_release_never_published_or_that_nothing_checks,
                provides_exactly_the_program_a_build_ran_with_and_prunes_it_but_for_apps
            );

            #[test]
            fn refuses_and_keeps_nothing_of_a_program_whose_archive_does_not_match() {
                let published = $crate::toolchains::Published::usual().programs_tampered();
                let (toolchains, _guard) = ($make)(&published);
                $crate::toolchains::refuses_and_keeps_nothing_of_a_program_whose_archive_does_not_match(
                    &toolchains,
                );
            }

            #[test]
            fn refuses_and_keeps_nothing_of_an_archive_that_does_not_match_its_sums() {
                let mut published = $crate::toolchains::Published::usual();
                published.tampered.push(weft_domain::Version::new(22, 11, 0));
                let (toolchains, _guard) = ($make)(&published);
                $crate::toolchains::refuses_and_keeps_nothing_of_an_archive_that_does_not_match_its_sums(&toolchains);
            }
        }
    };
}

#[doc(hidden)]
#[macro_export]
macro_rules! __toolchains_cases {
    ($make:expr; $($case:ident),+) => {
        $(
            #[test]
            fn $case() {
                let (toolchains, _guard) = ($make)(&$crate::toolchains::Published::usual());
                $crate::toolchains::$case(&toolchains);
            }
        )+
    };
}
