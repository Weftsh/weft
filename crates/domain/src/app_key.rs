//! An app's own key, `WEFT_TOKEN` (decision 0057): it names the team, project and environment it was given to, and
//! for production how many times its key had been rotated (decision 0187), and carries the control plane's signature
//! over them all. Making and checking the signature is a port's job; what is signed, how a key is written, and what
//! it may do are decided here.

use crate::env::EnvTarget;
use crate::ids::TeamId;
use crate::names::ProjectSlug;
use crate::time::Timestamp;

/// Who an app key says its holder is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppKey {
    pub team: TeamId,
    pub project: ProjectSlug,
    pub environment: EnvTarget,
    /// How many times production's key had been rotated when this one was made: 0 for a preview's, and for
    /// production's until its first rotation.
    pub generation: u32,
}

/// The first part of every key, so a key is known by sight and told apart from a server's (`wsa1`): `wak1` for a key
/// of generation 0, written as every key was before keys were rotated, and `wak2` for a later one.
const KIND: &str = "wak1";
const ROTATED_KIND: &str = "wak2";

/// How many times a project's production key was rotated, and by whom and when last (decision 0187).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ProductionKey {
    pub generation: u32,
    pub rotated: Option<Rotation>,
}

/// Who rotated a production key, as the activity log names them, and when.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rotation {
    pub by: String,
    pub at: Timestamp,
}

impl ProductionKey {
    /// Whether an app given generation `given` holds the key now in use: a revision with nothing recorded was built
    /// before keys were rotated, and holds generation 0's.
    pub fn held_by(&self, given: Option<u32>) -> bool {
        given.unwrap_or(0) == self.generation
    }
}

/// The variables every build and app is given beside its project's own: its key, where the control plane's API
/// is, and which project it is; the names the CLI reads. `WEFT_*` names are the platform's, so no variable of a
/// project's own can take one.
pub const KEY_VARIABLE: &str = "WEFT_TOKEN";
pub const API_VARIABLE: &str = "WEFT_API_URL";
pub const PROJECT_VARIABLE: &str = "WEFT_PROJECT";
/// Of those, the ones whose values are no secret, and so are left in logs.
pub const PLAIN_VARIABLES: [&str; 2] = [API_VARIABLE, PROJECT_VARIABLE];

/// What an app key was asked to do, as its operation reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AppAsks<'a> {
    /// Queue a background job for this project.
    Jobs { project: &'a str },
    /// Put, read, list or remove this project's blobs (decision 0058).
    Blobs { project: &'a str },
    /// Anything else.
    Other,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum AppRefused {
    #[error("an app's key (WEFT_TOKEN) may only queue background jobs and keep blobs for its own project")]
    NotForApps,
    #[error("an app's key (WEFT_TOKEN) is {0}'s: it may not act for another project")]
    OtherProject(String),
    #[error("background jobs run in production, so a preview's key (WEFT_TOKEN) cannot queue them")]
    Preview,
    #[error(
        "blobs are production's files, and a preview runs any branch's code, so a preview's key (WEFT_TOKEN) cannot \
         reach them"
    )]
    PreviewBlobs,
    #[error(
        "{0}'s production key (WEFT_TOKEN) was rotated, so this one is refused: production's app is given the new one \
         as it is deployed again"
    )]
    Rotated(String),
}

impl AppKey {
    /// What the control plane signs: what it is for, then the team, project and environment, and from the first
    /// rotation the generation, so a signature made for anything else (a server's key, another generation's) never
    /// reads as this one's. Generation 0's is what every key was signed over before keys were rotated.
    pub fn message(&self) -> Vec<u8> {
        let (team, project, environment) = (&self.team, &self.project, self.environment.as_str());
        match self.generation {
            0 => format!("weft app key v1\n{team}\n{project}\n{environment}"),
            generation => format!("weft app key v2\n{team}\n{project}\n{environment}\n{generation}"),
        }
        .into_bytes()
    }

    /// The key as the app holds it: `wak1.<team>.<project>.<environment>.<signature in hex>`, or from the first
    /// rotation `wak2.<team>.<project>.<environment>.<generation>.<signature in hex>`. None of them ever holds a dot.
    pub fn write(&self, signature: &[u8]) -> String {
        let hex: String = signature.iter().map(|byte| format!("{byte:02x}")).collect();
        let (team, project, environment) = (&self.team, &self.project, self.environment.as_str());
        match self.generation {
            0 => format!("{KIND}.{team}.{project}.{environment}.{hex}"),
            generation => format!("{ROTATED_KIND}.{team}.{project}.{environment}.{generation}.{hex}"),
        }
    }

    /// The names a key carries and its signature, or `None` for anything not written as an app key. Whether
    /// the signature is the control plane's is for the caller to check.
    pub fn read(key: &str) -> Option<(Self, Vec<u8>)> {
        let parts: Vec<&str> = key.split('.').collect();
        let (team, project, environment, generation, hex) = match parts.as_slice() {
            [KIND, team, project, environment, hex] => (*team, *project, *environment, 0, *hex),
            [ROTATED_KIND, team, project, environment, generation, hex] => {
                (*team, *project, *environment, rotated(generation)?, *hex)
            }
            _ => return None,
        };
        if hex.is_empty() || hex.len() % 2 != 0 {
            return None;
        }
        let signature = hex
            .as_bytes()
            .chunks(2)
            .map(|pair| u8::from_str_radix(std::str::from_utf8(pair).ok()?, 16).ok())
            .collect::<Option<Vec<u8>>>()?;
        let key = Self {
            team: TeamId::parse(team).ok()?,
            project: ProjectSlug::parse(project).ok()?,
            environment: EnvTarget::parse(environment).ok()?,
            generation,
        };
        Some((key, signature))
    }

    /// Whether this key is the one in use (decision 0187): production's is taken only while its generation is the
    /// project's, so a rotated key is refused from the rotation on. A preview's key is never rotated.
    pub fn current(&self, production: &ProductionKey) -> Result<(), AppRefused> {
        if self.environment == EnvTarget::Production && self.generation != production.generation {
            return Err(AppRefused::Rotated(self.project.to_string()));
        }
        Ok(())
    }

    /// Whether this key may do what it asks: queue jobs for its own project and keep its blobs, from production.
    /// Nothing else.
    pub fn allows(&self, asks: AppAsks<'_>) -> Result<(), AppRefused> {
        let (project, from_preview) = match asks {
            AppAsks::Other => return Err(AppRefused::NotForApps),
            AppAsks::Jobs { project } => (project, AppRefused::Preview),
            AppAsks::Blobs { project } => (project, AppRefused::PreviewBlobs),
        };
        if project != self.project.as_str() {
            return Err(AppRefused::OtherProject(self.project.to_string()));
        }
        if self.environment != EnvTarget::Production {
            return Err(from_preview);
        }
        Ok(())
    }
}

/// A rotated key's generation as written: 1 or more, in decimal with no leading zero, so each generation is written
/// one way.
fn rotated(text: &str) -> Option<u32> {
    let generation: u32 = text.parse().ok()?;
    (generation > 0 && generation.to_string() == text).then_some(generation)
}

#[cfg(test)]
#[path = "app_key_tests.rs"]
mod tests;
