//! What a token made for an agent may reach (decision 0030): one project, its previews or production too,
//! until a set day. What a request needs is worked out from its operation and inputs elsewhere; whether a
//! scope allows it is decided here.

use std::fmt;
use std::time::Duration;

use crate::names::ProjectSlug;
use crate::time::Timestamp;

/// How far into its project an agent token reaches.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Reach {
    /// Reading the project, and changing what only its previews see.
    Previews,
    /// Everything in the project, production included.
    Production,
}

impl Reach {
    pub fn parse(text: &str) -> Result<Self, TokenError> {
        match text {
            "previews" | "preview" => Ok(Self::Previews),
            "production" => Ok(Self::Production),
            other => Err(TokenError::Reach(other.to_owned())),
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Previews => "previews",
            Self::Production => "production",
        }
    }
}

impl fmt::Display for Reach {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// What an agent token may reach.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentScope {
    pub project: ProjectSlug,
    pub reach: Reach,
}

impl fmt::Display for AgentScope {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.reach {
            Reach::Previews => write!(f, "the previews of {}", self.project),
            Reach::Production => write!(f, "{}, production included", self.project),
        }
    }
}

/// What a request needs from the token that sends it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Needs {
    /// Any token: saying who it is.
    Nothing,
    /// The team's own things (members, servers, clouds, tokens, new projects): a person or the operator.
    Team,
    /// One project, as far as `reach` into it.
    Project { project: String, reach: Reach },
}

/// Why an agent token was refused, in words its agent can pass on.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum Refused {
    #[error("an agent token cannot do this: it needs a person's token or the operator's")]
    Team,
    #[error("this token reaches {project} only, not {asked}")]
    OtherProject { project: ProjectSlug, asked: String },
    #[error(
        "this token reaches the previews of {project} only: this changes or reads production. Make a token \
         with `--reach production` for that"
    )]
    Production { project: ProjectSlug },
}

/// Whether `scope` allows what a request `needs`.
pub fn allows(scope: &AgentScope, needs: &Needs) -> Result<(), Refused> {
    match needs {
        Needs::Team => Err(Refused::Team),
        Needs::Project { project, .. } if project != scope.project.as_str() => {
            Err(Refused::OtherProject { project: scope.project.clone(), asked: project.clone() })
        }
        Needs::Project { reach, .. } if *reach > scope.reach => {
            Err(Refused::Production { project: scope.project.clone() })
        }
        Needs::Nothing | Needs::Project { .. } => Ok(()),
    }
}

/// Days a token works for unless said.
pub const DEFAULT_DAYS: u64 = 30;
/// The most days a token may work for.
pub const MOST_DAYS: u64 = 365;

/// Why a token was not made.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum TokenError {
    #[error("`{0}` is not a reach: previews or production")]
    Reach(String),
    #[error("a token works for 1 to {MOST_DAYS} days, not {0}")]
    Days(u64),
    #[error("`{0}` is not a token name: 1 to 40 letters, digits, `-`, `_` or `.`")]
    Name(String),
}

/// When a token made `now` for `days` days stops working.
pub fn expires_at(now: Timestamp, days: u64) -> Result<Timestamp, TokenError> {
    if !(1..=MOST_DAYS).contains(&days) {
        return Err(TokenError::Days(days));
    }
    Ok(now.plus(Duration::from_secs(days * 24 * 3600)))
}

/// A token's name, as its person calls the agent: `claude`, `ci-release`.
pub fn check_token_name(name: &str) -> Result<(), TokenError> {
    let fits = |c: char| c.is_ascii_alphanumeric() || "-_.".contains(c);
    if (1..=40).contains(&name.len()) && name.chars().all(fits) {
        Ok(())
    } else {
        Err(TokenError::Name(name.to_owned()))
    }
}

#[cfg(test)]
#[path = "agent_token_tests.rs"]
mod tests;
