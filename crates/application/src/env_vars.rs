//! A project's environment variables: set for production, previews or both; listed without their values;
//! opened for one environment, which is what `env pull` shows and what that environment's builds get.

use std::collections::{BTreeMap, BTreeSet};

use weft_domain::{EnvError, EnvName, EnvTarget, ProjectId, Timestamp, check_env_value};
use weft_ports::{Clock, EnvStore, EnvStoreError, Sealer, StoredEnv};

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum EnvVarError {
    #[error("{0}")]
    Invalid(#[from] EnvError),
    #[error("{0} does not open: was WEFT_SECRET_KEY changed? Set it again with `weft env set`")]
    Unreadable(EnvName),
    #[error("variables are unavailable right now: {0}")]
    Unavailable(String),
}

impl From<EnvStoreError> for EnvVarError {
    fn from(error: EnvStoreError) -> Self {
        match error {
            EnvStoreError::Unavailable(detail) => Self::Unavailable(detail),
        }
    }
}

/// One variable in a listing: which environments have a value, never the values.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EnvListing {
    pub name: EnvName,
    pub targets: Vec<EnvTarget>,
    pub updated_at: Timestamp,
}

/// The ports variable use cases need.
#[derive(Debug)]
pub struct EnvVars<'a, S, X: ?Sized, C: ?Sized> {
    pub store: &'a S,
    pub sealer: &'a X,
    pub clock: &'a C,
}

/// What a sealed value is bound to: opening it for any other project or name fails.
fn context(project: &ProjectId, name: &EnvName) -> String {
    format!("{project}/{name}")
}

impl<S: EnvStore, X: Sealer + ?Sized, C: Clock + ?Sized> EnvVars<'_, S, X, C> {
    /// Sets `name` to `value` in the environments `targets` names (`production`, `preview`, both
    /// comma-separated, or empty for both). Returns the name and environments set.
    pub async fn set(
        &self,
        project: &ProjectId,
        name: &str,
        value: &str,
        targets: &str,
    ) -> Result<(EnvName, BTreeSet<EnvTarget>), EnvVarError> {
        let name = EnvName::parse(name)?;
        check_env_value(value)?;
        let targets = EnvTarget::parse_list(targets)?;
        let sealed = self.sealer.seal(value, &context(project, &name));
        for target in &targets {
            let stored = StoredEnv {
                name: name.clone(),
                target: *target,
                sealed: sealed.clone(),
                updated_at: self.clock.now(),
            };
            self.store.set(project, stored).await?;
        }
        Ok((name, targets))
    }

    /// Removes `name` from every environment; whether it was set.
    pub async fn unset(&self, project: &ProjectId, name: &str) -> Result<bool, EnvVarError> {
        Ok(self.store.unset(project, &EnvName::parse(name)?).await?)
    }

    /// Every variable and the environments it has a value for, sorted by name.
    pub async fn list(&self, project: &ProjectId) -> Result<Vec<EnvListing>, EnvVarError> {
        let mut listing: Vec<EnvListing> = Vec::new();
        for stored in self.store.list(project).await? {
            match listing.last_mut() {
                Some(last) if last.name == stored.name => {
                    last.targets.push(stored.target);
                    last.updated_at = last.updated_at.max(stored.updated_at);
                }
                _ => listing.push(EnvListing {
                    name: stored.name,
                    targets: vec![stored.target],
                    updated_at: stored.updated_at,
                }),
            }
        }
        Ok(listing)
    }

    /// Every variable's value in one environment, opened.
    pub async fn values(
        &self,
        project: &ProjectId,
        target: EnvTarget,
    ) -> Result<BTreeMap<String, String>, EnvVarError> {
        let mut values = BTreeMap::new();
        for stored in self.store.list(project).await?.into_iter().filter(|s| s.target == target) {
            let value = self
                .sealer
                .open(&stored.sealed, &context(project, &stored.name))
                .map_err(|_| EnvVarError::Unreadable(stored.name.clone()))?;
            values.insert(stored.name.to_string(), value);
        }
        Ok(values)
    }
}

#[cfg(test)]
#[path = "env_vars_tests.rs"]
mod tests;
