//! The `Toolchains` contract's cases for Hugo and Zola (decision 0157), run by `toolchains_contract!` over what
//! `Published::usual` publishes.

use std::time::Duration;

use weft_domain::{ProgramAsk, ProgramVersion, SiteProgram, Toolchain, ToolchainAsk, Version};
use weft_ports::{ToolchainError, Toolchains};

use crate::toolchains::{names, nothing};

fn program(program: SiteProgram, version: Option<Version>) -> ToolchainAsk {
    ToolchainAsk { program: Some(ProgramAsk { program, version }), ..nothing() }
}

fn release(program: SiteProgram, version: Version) -> ProgramVersion {
    ProgramVersion { program, version }
}

pub fn provides_hugo_at_vercels_default_or_the_version_asked(toolchains: &impl Toolchains) {
    let default = toolchains.provide(&program(SiteProgram::Hugo, None)).unwrap();
    assert_eq!(default.toolchain.program, Some(release(SiteProgram::Hugo, Version::new(0, 58, 2))));
    assert_eq!(names(&default), ["Node 22.11.0", "Hugo 0.58.2"]);
    let hugo = default.parts.last().unwrap();
    assert!(hugo.fetched_from.is_some(), "{default:?}");
    assert!(hugo.folder.is_absolute(), "{default:?}");
    assert_eq!(default.folders().first(), Some(&hugo.folder), "Hugo comes first on the build's PATH");
    let asked = toolchains.provide(&program(SiteProgram::Hugo, Some(Version::new(0, 139, 0)))).unwrap();
    assert_eq!(asked.toolchain.program, Some(release(SiteProgram::Hugo, Version::new(0, 139, 0))));
    let again = toolchains.provide(&program(SiteProgram::Hugo, None)).unwrap();
    assert!(again.parts.iter().all(|part| part.fetched_from.is_none()), "kept for the next build: {again:?}");
}

pub fn provides_zola_checked_by_githubs_digest_or_a_pin(toolchains: &impl Toolchains) {
    for version in [Version::new(0, 13, 0), Version::new(0, 19, 1), Version::new(0, 21, 0)] {
        let provided = toolchains.provide(&program(SiteProgram::Zola, Some(version))).unwrap();
        assert_eq!(provided.toolchain.program, Some(release(SiteProgram::Zola, version)));
        assert_eq!(names(&provided).last().map(|name| name.to_string()), Some(format!("Zola {version}")));
    }
    let default = toolchains.provide(&program(SiteProgram::Zola, None)).unwrap();
    assert_eq!(default.toolchain.program, Some(release(SiteProgram::Zola, Version::new(0, 13, 0))));
}

pub fn refuses_a_program_release_never_published_or_that_nothing_checks(toolchains: &impl Toolchains) {
    let never = toolchains.provide(&program(SiteProgram::Hugo, Some(Version::new(0, 999, 0)))).unwrap_err();
    assert_eq!(never, ToolchainError::NoMatch("Hugo 0.999.0 is not published".to_owned()));
    let never = toolchains.provide(&program(SiteProgram::Zola, Some(Version::new(0, 999, 0)))).unwrap_err();
    assert_eq!(never, ToolchainError::NoMatch("Zola 0.999.0 is not published".to_owned()));
    for _ in 0..2 {
        let unchecked =
            toolchains.provide(&program(SiteProgram::Zola, Some(Version::new(0, 15, 0)))).unwrap_err();
        let said = unchecked.to_string();
        assert!(matches!(unchecked, ToolchainError::Unchecked(_)), "{unchecked:?}");
        assert!(
            said.starts_with("Zola 0.15.0 cannot be checked: GitHub keeps no digest of zola-v0.15.0-"),
            "{said}"
        );
        assert!(said.ends_with("and Weft pins no sum of it"), "{said}");
    }
}

pub fn provides_exactly_the_program_a_build_ran_with_and_prunes_it_but_for_apps(
    toolchains: &impl Toolchains,
) {
    let ran = Toolchain {
        node: Version::new(22, 11, 0),
        manager: None,
        bun: None,
        program: Some(release(SiteProgram::Zola, Version::new(0, 19, 1))),
    };
    assert_eq!(toolchains.provide(&ran.ask()).unwrap().toolchain, ran);
    toolchains.provide(&program(SiteProgram::Hugo, None)).unwrap();
    let removed = toolchains.prune(&[ran], Duration::ZERO).unwrap();
    assert_eq!(removed, ["Hugo 0.58.2"], "Zola was kept for the app built with it");
    assert_eq!(toolchains.prune(&[], Duration::ZERO).unwrap(), ["Node 22.11.0", "Zola 0.19.1"]);
}

/// Run with every program release's archive changed after what checks it was taken.
pub fn refuses_and_keeps_nothing_of_a_program_whose_archive_does_not_match(toolchains: &impl Toolchains) {
    let cases = [
        (SiteProgram::Hugo, Version::new(0, 58, 2), "hugo_0.58.2_checksums.txt"),
        (SiteProgram::Zola, Version::new(0, 19, 1), "the sum Weft pins"),
        (SiteProgram::Zola, Version::new(0, 21, 0), "GitHub's digest"),
    ];
    for (tool, version, against) in cases {
        for _ in 0..2 {
            let refused = toolchains.provide(&program(tool, Some(version))).unwrap_err();
            let ToolchainError::Mismatch { what, against: said } = &refused else { panic!("{refused:?}") };
            assert!(what.starts_with(tool.program()) && what.ends_with(".tar.gz"), "{refused:?}");
            assert!(what.contains(&version.to_string()), "{refused:?}");
            assert_eq!(said, against, "{refused:?}");
        }
    }
}
