//! What product analytics knows a team by (decision 0028): an id that says nothing of who the team is. A person's own team
//! is named after their login, and logins are public, so its id is made with a key: without it, nobody can try them all.

use std::fmt::Display;
use std::sync::Arc;

use weft_adapter_crypto::{RandomTokens, sha256_hex};
use weft_domain::{AnalyticsId, TeamId};
use weft_ports::Tokens;

use crate::state::{AppState, Stores};

/// The key teams' ids are made with, which is never shown.
#[derive(Clone)]
pub struct AnalyticsKey(Arc<str>);

impl Default for AnalyticsKey {
    /// One of its own, which lives as long as this process.
    fn default() -> Self {
        Self::new(&RandomTokens.issue())
    }
}

impl AnalyticsKey {
    pub fn new(key: &str) -> Self {
        Self(key.into())
    }

    /// The key `kept` reads from the database, when `sends` says that product analytics are sent. When they are not, it is
    /// not read.
    ///
    /// # Errors
    /// When it cannot be read: events under ids of another key would count each team as a new one.
    pub async fn read<E: Display>(
        sends: bool,
        kept: impl Future<Output = Result<String, E>>,
    ) -> anyhow::Result<Self> {
        if !sends {
            return Ok(Self::default());
        }
        let key = kept.await.map_err(|error| {
            anyhow::anyhow!(
                "WEFT_POSTHOG_KEY is set, and the key teams' ids in PostHog are made with was not read from the table \
                 analytics_key: {error}"
            )
        })?;
        Ok(Self::new(&key))
    }

    /// The first 24 hexadecimal characters of the key's and the team's digest, which `AnalyticsId` writes after `anon_`.
    pub(crate) fn id_of(&self, team: &TeamId) -> AnalyticsId {
        let digest = sha256_hex(format!("{}{team}", self.0).as_bytes());
        let first = digest.get(..24).and_then(|first| u128::from_str_radix(first, 16).ok());
        AnalyticsId::new(first.unwrap_or_default())
    }
}

impl std::fmt::Debug for AnalyticsKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("AnalyticsKey(..)")
    }
}

impl<S: Stores> AppState<S> {
    /// What product analytics knows `team` by: the only name of a team that is ever sent there.
    pub(crate) fn analytics_id(&self, team: &TeamId) -> AnalyticsId {
        self.database.analytics_key.id_of(team)
    }
}

#[cfg(test)]
#[path = "analytics_id_tests.rs"]
mod tests;
