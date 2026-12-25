//! Which program wrote a line, in which of its modules and in which release (decision 0252). The control plane's own are
//! words of the program itself. A server's are text that somebody sent, so they are checked, and there is no other way
//! to have them in a [`super::LogLine`].

use std::borrow::Cow;

use super::cleaned::reads_as_a_key;

/// The most characters of the module of a server's line.
const MOST_OF_A_MODULE: usize = 200;
/// The most digits of each number of a release.
const MOST_DIGITS: usize = 5;
/// What stands for a release that is not written as Weft's are.
const UNKNOWN: &str = "unknown";

/// The programs of Weft's that write lines.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Program {
    ControlPlane,
    Agent,
    Router,
}

impl Program {
    /// The crates whose lines are taken from this program when a server sends them: none of the control plane's, which
    /// writes its own. A test beside each program holds its list to its code.
    #[must_use]
    pub fn crates_of_servers(self) -> &'static [&'static str] {
        match self {
            Self::ControlPlane => &[],
            Self::Agent => &["weft_agent", "weft_adapter_buildah", "weft_adapter_runc", "weft_application"],
            Self::Router => &["weft_router"],
        }
    }
}

/// Where a line is from. Its parts are private: whoever makes a line has them from the program as it was built, or
/// checked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Origin {
    program: Program,
    module: Cow<'static, str>,
    release: Cow<'static, str>,
}

impl Origin {
    /// Of a line the control plane wrote itself. Both are its own words, never made of what it read as it ran.
    #[must_use]
    pub const fn control_plane(module: &'static str, release: &'static str) -> Self {
        Self {
            program: Program::ControlPlane,
            module: Cow::Borrowed(module),
            release: Cow::Borrowed(release),
        }
    }

    /// Of a line of `program` that a server sent. None, and so no line, when `module` is not one of that program's. A
    /// release that is not written as Weft's are is `unknown`: a program sends `weft_contracts::VERSION`, never
    /// `weft_contracts::release()`, which has a commit in it.
    #[must_use]
    pub fn of_server(program: Program, module: &str, release: &str) -> Option<Self> {
        let release = if is_release(release) { Cow::Owned(release.to_owned()) } else { UNKNOWN.into() };
        is_module_of(program, module).then(|| Self { program, module: module.to_owned().into(), release })
    }

    pub fn program(&self) -> Program {
        self.program
    }

    pub fn module(&self) -> &str {
        &self.module
    }

    pub fn release(&self) -> &str {
        &self.release
    }
}

/// Whether `module` is a crate on `program`'s list, whole, and then names as Rust has them, none of which reads as a key.
fn is_module_of(program: Program, module: &str) -> bool {
    let named = |part: &str| {
        // No name in Rust begins with a digit, and a part of an IPv6 address can: `fe80::1`.
        part.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
            && part.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
    };
    let mut parts = module.split("::");
    module.len() <= MOST_OF_A_MODULE
        && parts.next().is_some_and(|first| program.crates_of_servers().contains(&first))
        && parts.all(named)
        && !reads_as_a_key(module)
}

/// Whether `release` is three numbers, with `-rc.` and a number after them or not: `0.1.11`, `0.2.0-rc.1`.
fn is_release(release: &str) -> bool {
    let number =
        |text: &str| (1..=MOST_DIGITS).contains(&text.len()) && text.bytes().all(|b| b.is_ascii_digit());
    let (numbers, candidate) =
        release.split_once("-rc.").map_or((release, None), |(numbers, rc)| (numbers, Some(rc)));
    numbers.split('.').count() == 3 && numbers.split('.').all(number) && candidate.is_none_or(number)
}

#[cfg(test)]
#[path = "origin_tests.rs"]
mod tests;
