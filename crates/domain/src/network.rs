//! Private networks between a team's apps (decision 0167): which projects reach which at `http://<project>.internal`,
//! which of a target's deployments a call reaches, and why a call is refused.
//!
//! A network is a team's and holds projects. Two projects reach each other only when one network holds both; a project
//! always reaches itself (a worker calling its own web process). Production reaches production; a preview reaches the
//! target's preview of its own branch, as Vercel's Related Projects pairs them, and the target's production only where a
//! network holding both says previews may.

use std::collections::BTreeSet;
use std::fmt;

use crate::ids::{ProjectId, TeamId};
use crate::names::ProjectSlug;

/// Most projects one network holds.
pub const MAX_PROJECTS: usize = 100;
/// Most networks one team has.
pub const MAX_NETWORKS: usize = 50;
/// Longest network name.
pub const MAX_NAME_LEN: usize = 30;
/// What an app adds to a project's name to call it: `api.internal`.
pub const INTERNAL_SUFFIX: &str = ".internal";

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum NetworkError {
    #[error(
        "a network name is 1 to {MAX_NAME_LEN} lowercase letters, digits and single hyphens, starting with a letter"
    )]
    BadName,
    #[error("a network holds at most {MAX_PROJECTS} projects")]
    TooManyProjects,
}

/// A network's name, unique in its team: `shop`, `back-office`.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct NetworkName(String);

impl NetworkName {
    pub fn parse(name: &str) -> Result<Self, NetworkError> {
        let first = name.chars().next().ok_or(NetworkError::BadName)?;
        let allowed = name.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-');
        if name.len() > MAX_NAME_LEN
            || !allowed
            || !first.is_ascii_lowercase()
            || name.ends_with('-')
            || name.contains("--")
        {
            return Err(NetworkError::BadName);
        }
        Ok(Self(name.to_owned()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for NetworkName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// One of a team's networks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Network {
    pub team: TeamId,
    pub name: NetworkName,
    pub projects: BTreeSet<ProjectId>,
    /// Whether a preview whose target has no preview of its branch reaches the target's production instead.
    pub previews_reach_production: bool,
}

/// One change to a network, applied in one step so a store can make it under one lock.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NetworkChange {
    Add(BTreeSet<ProjectId>),
    Remove(ProjectId),
    PreviewsReachProduction(bool),
}

impl Network {
    pub fn new(team: TeamId, name: NetworkName) -> Self {
        Self { team, name, projects: BTreeSet::new(), previews_reach_production: false }
    }

    /// Whether this network holds both projects.
    pub fn holds(&self, a: &ProjectId, b: &ProjectId) -> bool {
        self.projects.contains(a) && self.projects.contains(b)
    }

    /// Applies `change`; a network past its limit is refused and left as it was.
    pub fn apply(&mut self, change: NetworkChange) -> Result<(), NetworkError> {
        match change {
            NetworkChange::Add(projects) => {
                if self.projects.union(&projects).count() > MAX_PROJECTS {
                    return Err(NetworkError::TooManyProjects);
                }
                self.projects.extend(projects);
            }
            NetworkChange::Remove(project) => {
                self.projects.remove(&project);
            }
            NetworkChange::PreviewsReachProduction(on) => self.previews_reach_production = on,
        }
        Ok(())
    }
}

/// Which of a project's deployments makes a call, or takes one: production's, or a branch's preview.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Side {
    Production,
    /// A preview of this git branch, as it was pushed.
    Preview(String),
}

impl Side {
    pub const fn environment(&self) -> &'static str {
        match self {
            Self::Production => "production",
            Self::Preview(_) => "preview",
        }
    }

    pub fn branch(&self) -> Option<&str> {
        match self {
            Self::Production => None,
            Self::Preview(branch) => Some(branch),
        }
    }
}

/// What a call's target has deployed.
#[derive(Debug, Clone, Copy)]
pub struct Target<'a> {
    pub project: &'a ProjectId,
    /// Whether it has a production deployment.
    pub production: bool,
    /// The branches it has a ready preview of.
    pub previews: &'a BTreeSet<String>,
}

/// Why a call is refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refused {
    /// No network holds both projects.
    NoNetwork,
    /// The caller is a preview, the target has no preview of its branch, and no network lets previews reach production.
    NoPreview { network: NetworkName },
    /// What the call would reach is not deployed.
    NotDeployed,
}

impl Refused {
    /// The status the router answers with: 403 when the caller may never reach the target, 503 when it may once the
    /// target is deployed.
    pub const fn status(&self) -> u16 {
        match self {
            Self::NoNetwork => 403,
            Self::NoPreview { .. } | Self::NotDeployed => 503,
        }
    }

    /// What the router tells the caller.
    pub fn why(&self, caller: &ProjectSlug, target: &ProjectSlug, side: &Side) -> String {
        match (self, side) {
            (Self::NoNetwork, _) => format!("{caller} shares no network with {target}."),
            (Self::NoPreview { network }, Side::Preview(branch)) => {
                format!("{target} has no preview of {branch}, and {network} keeps previews from production.")
            }
            (Self::NotDeployed, Side::Preview(branch)) => {
                format!("{target} has no preview of {branch} and nothing in production yet.")
            }
            (Self::NotDeployed | Self::NoPreview { .. }, Side::Production) => {
                format!("{target} has nothing in production yet.")
            }
        }
    }
}

/// Which of `target`'s deployments a call from `caller`'s `side` reaches, or why it is refused.
pub fn reach(
    networks: &[Network],
    caller: &ProjectId,
    side: &Side,
    target: Target<'_>,
) -> Result<Side, Refused> {
    let shared: Vec<&Network> =
        networks.iter().filter(|network| network.holds(caller, target.project)).collect();
    if shared.is_empty() && caller != target.project {
        return Err(Refused::NoNetwork);
    }
    match side {
        Side::Production if target.production => Ok(Side::Production),
        Side::Production => Err(Refused::NotDeployed),
        Side::Preview(branch) if target.previews.contains(branch) => Ok(Side::Preview(branch.clone())),
        Side::Preview(_) => match shared.iter().find(|network| network.previews_reach_production) {
            Some(_) if target.production => Ok(Side::Production),
            Some(_) => Err(Refused::NotDeployed),
            None => match shared.first() {
                Some(network) => Err(Refused::NoPreview { network: network.name.clone() }),
                None => Err(Refused::NotDeployed),
            },
        },
    }
}

/// The project an app names when it calls `host`: `api.internal` (any case, any port) is `api`.
pub fn internal_target(host: &str) -> Option<ProjectSlug> {
    let name = host
        .rsplit_once(':')
        .map_or(host, |(name, port)| if port.chars().all(|c| c.is_ascii_digit()) { name } else { host });
    let name = name.to_ascii_lowercase();
    ProjectSlug::parse(name.strip_suffix(INTERNAL_SUFFIX)?).ok()
}

/// Who called, as Vercel's OIDC tokens name a deployment: `team:<team>:project:<name>:environment:<environment>`.
pub fn caller_subject(team: &TeamId, project: &ProjectSlug, side: &Side) -> String {
    format!("team:{team}:project:{project}:environment:{}", side.environment())
}

#[cfg(test)]
#[path = "network_tests.rs"]
mod tests;
