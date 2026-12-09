//! Programs a site builds with that are not Node packages (decision 0157): Hugo and Zola, at the version the build's
//! `HUGO_VERSION` or `ZOLA_VERSION` names, else the one Vercel builds with when it names none.

use std::fmt;

use serde::{Deserialize, Serialize};

use crate::connect::Arch;
use crate::version_range::Version;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SiteProgram {
    Hugo,
    Zola,
}

impl SiteProgram {
    pub const ALL: [Self; 2] = [Self::Hugo, Self::Zola];

    /// As a person reads it.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Hugo => "Hugo",
            Self::Zola => "Zola",
        }
    }

    /// Its program's file, and the folder the server keeps its releases in.
    pub const fn program(self) -> &'static str {
        match self {
            Self::Hugo => "hugo",
            Self::Zola => "zola",
        }
    }

    /// The build variable that names its version, as on Vercel.
    pub const fn variable(self) -> &'static str {
        match self {
            Self::Hugo => "HUGO_VERSION",
            Self::Zola => "ZOLA_VERSION",
        }
    }

    /// The version Vercel builds with when the variable names none: the Hugo `@vercel/static-build` fetches, and the
    /// Zola its build image has (`@vercel/frameworks`' `defaultVersion`).
    pub const fn vercel_default(self) -> Version {
        match self {
            Self::Hugo => Version::new(0, 58, 2),
            Self::Zola => Version::new(0, 13, 0),
        }
    }

    /// Its GitHub repository, `owner/name`, whose releases publish it.
    pub const fn repository(self) -> &'static str {
        match self {
            Self::Hugo => "gohugoio/hugo",
            Self::Zola => "getzola/zola",
        }
    }

    /// Its release archives' names for `version` on a server of `arch`, the one to take first first: Hugo's extended
    /// build before its standard one, each by the names Hugo has given it (`linux-amd64` from 0.103, `Linux-64bit`
    /// before); Zola's one build for the processor.
    pub fn archives(self, version: Version, arch: Arch) -> Vec<String> {
        match self {
            Self::Hugo => {
                let suffixes: &[&str] = match arch {
                    Arch::X86_64 => &["linux-amd64", "Linux-64bit"],
                    Arch::Aarch64 => &["linux-arm64", "Linux-ARM64"],
                };
                ["hugo_extended_", "hugo_"]
                    .iter()
                    .flat_map(|prefix| {
                        suffixes.iter().map(move |suffix| format!("{prefix}{version}_{suffix}.tar.gz"))
                    })
                    .collect()
            }
            Self::Zola => {
                let target = match arch {
                    Arch::X86_64 => "x86_64-unknown-linux-gnu",
                    Arch::Aarch64 => "aarch64-unknown-linux-gnu",
                };
                vec![format!("zola-v{version}-{target}.tar.gz")]
            }
        }
    }

    /// The program whose folder on the server is `folder`.
    pub fn from_program(folder: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|program| program.program() == folder)
    }
}

/// A site program a build asks for: at `version`, or, with none, the version the build's variables name, else Vercel's
/// default.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ProgramAsk {
    pub program: SiteProgram,
    pub version: Option<Version>,
}

/// A variable that names a site program's version in a way that is not one.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{variable} is `{value}`, which is not a version: Weft reads a release as three numbers, as 0.19.1")]
pub struct ProgramVersionError {
    pub variable: &'static str,
    pub value: String,
}

impl ProgramAsk {
    /// Any version.
    pub const fn of(program: SiteProgram) -> Self {
        Self { program, version: None }
    }

    /// The exact release this ask is for, given the build's variables `env`.
    pub fn resolve(self, env: &[(String, String)]) -> Result<ProgramVersion, ProgramVersionError> {
        let version = match (self.version, named(self.program, env)) {
            (Some(version), _) => version,
            (None, Some(value)) => Version::parse(value).ok_or_else(|| ProgramVersionError {
                variable: self.program.variable(),
                value: value.chars().take(64).collect(),
            })?,
            (None, None) => self.program.vercel_default(),
        };
        Ok(ProgramVersion { program: self.program, version })
    }

    /// The program a build gets for its variables alone, with none from its preset: Hugo where `HUGO_VERSION` is set,
    /// else Zola where `ZOLA_VERSION` is, as Vercel's static build fetches either whatever the framework.
    pub fn named_by(env: &[(String, String)]) -> Option<Self> {
        SiteProgram::ALL.into_iter().find(|program| named(*program, env).is_some()).map(Self::of)
    }
}

/// What the build's variables name as `program`'s version, when they set it to something.
fn named(program: SiteProgram, env: &[(String, String)]) -> Option<&str> {
    env.iter()
        .rev()
        .find(|(name, _)| name == program.variable())
        .map(|(_, value)| value.trim())
        .filter(|value| !value.is_empty())
}

/// The exact site program a build ran with.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProgramVersion {
    pub program: SiteProgram,
    pub version: Version,
}

impl ProgramVersion {
    /// Asks for exactly this release again.
    pub const fn ask(self) -> ProgramAsk {
        ProgramAsk { program: self.program, version: Some(self.version) }
    }
}

/// `Zola 0.19.1`.
impl fmt::Display for ProgramVersion {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} {}", self.program.name(), self.version)
    }
}

#[cfg(test)]
#[path = "site_program_tests.rs"]
mod tests;
