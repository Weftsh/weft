//! A project's environment variables: set for production, previews or both; listed without their values;
//! opened for one environment, which is what `env pull` shows and what that environment's builds get;
//! copied between projects on the same team (decision 0200).

use std::collections::{BTreeMap, BTreeSet};

use weft_domain::{EnvError, EnvName, EnvTarget, ProjectId, ServiceId, Timestamp, check_env_value};
use weft_ports::{Clock, EnvStore, EnvStoreError, Sealer, StoredEnv};

use crate::env_edit::Opened;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum EnvVarError {
    #[error("{0}")]
    Invalid(#[from] EnvError),
    #[error("{0} does not open: was WEFT_SECRET_KEY changed? Set it again with `weft env set`")]
    Unreadable(EnvName),
    /// Asked by someone held to previews: production's value read, written over or taken away.
    #[error(
        "production's `{0}` is not this token's to read, change or remove: it reaches previews alone. Give previews a \
         value of their own, or ask with a token that reaches production"
    )]
    OutOfReach(EnvName),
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
    pub write_only: bool,
    pub updated_at: Timestamp,
}

/// What a set did, or would do: the name, the environments set, and which of them had a value already.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EnvSet {
    pub name: EnvName,
    pub targets: BTreeSet<EnvTarget>,
    pub replaced: BTreeSet<EnvTarget>,
    pub write_only: bool,
}

/// What a copy did, or would do: names only, never values.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EnvCopy {
    pub copied: Vec<EnvName>,
    pub overwritten: Vec<EnvName>,
    pub skipped: Vec<EnvName>,
}

/// The ports variable use cases need.
#[derive(Debug)]
pub struct EnvVars<'a, S, X: ?Sized, C: ?Sized> {
    pub store: &'a S,
    pub sealer: &'a X,
    pub clock: &'a C,
}

/// What a sealed value is bound to: opening it for any other project or name fails.
pub(crate) fn context(project: &ProjectId, name: &EnvName) -> String {
    format!("{project}/{name}")
}

impl<S: EnvStore, X: Sealer + ?Sized, C: Clock + ?Sized> EnvVars<'_, S, X, C> {
    /// Sets `name` to `value` in the environments `targets` names (`production`, `preview`, both
    /// comma-separated, or empty for both): what was set, and which of those had a value already. An empty one is
    /// refused: a value that is there already is kept by an `edit`.
    pub async fn set(
        &self,
        project: &ProjectId,
        name: &str,
        value: &str,
        targets: &str,
        write_only: bool,
    ) -> Result<EnvSet, EnvVarError> {
        let name = EnvName::parse(name)?;
        if value.is_empty() {
            return Err(EnvVarError::Invalid(EnvError::EmptyValue));
        }
        check_env_value(value)?;
        let targets = EnvTarget::parse_list(targets)?;
        let replaced = self.targets_of(project, &name).await?.intersection(&targets).copied().collect();
        for target in &targets {
            self.keep(project, &name, &Opened::of(*target, value.to_owned()), write_only).await?;
        }
        Ok(EnvSet { name, targets, replaced, write_only })
    }

    /// Keeps a value for the environment it is for, and no other, as the team's own.
    pub(crate) async fn keep(
        &self,
        project: &ProjectId,
        name: &EnvName,
        opened: &Opened,
        write_only: bool,
    ) -> Result<(), EnvVarError> {
        Ok(self.store.set(project, self.sealed(project, name, opened, write_only, None)).await?)
    }

    /// A value sealed to its project and name, for the environment it is for: the one way one is made to be kept.
    /// `service` is the marketplace service that writes it, none for the team.
    pub(crate) fn sealed(
        &self,
        project: &ProjectId,
        name: &EnvName,
        opened: &Opened,
        write_only: bool,
        service: Option<&ServiceId>,
    ) -> StoredEnv {
        StoredEnv {
            name: name.clone(),
            target: opened.target(),
            sealed: self.sealer.seal(opened.value(), &context(project, name)),
            write_only,
            service: service.cloned(),
            updated_at: self.clock.now(),
        }
    }

    /// Opens a value `project` has, for the environment it is for.
    pub(crate) fn open(&self, project: &ProjectId, stored: &StoredEnv) -> Result<Opened, EnvVarError> {
        let value = self.sealer.open(&stored.sealed, &context(project, &stored.name));
        let value = value.map_err(|_| EnvVarError::Unreadable(stored.name.clone()))?;
        Ok(Opened::of(stored.target, value))
    }

    /// Removes `name` from every environment; whether it was set.
    pub async fn unset(&self, project: &ProjectId, name: &str) -> Result<bool, EnvVarError> {
        Ok(self.store.unset(project, &EnvName::parse(name)?).await?)
    }

    /// Whether `unset` would remove anything, refused for whatever `unset` would be, and nothing removed.
    pub async fn would_unset(&self, project: &ProjectId, name: &str) -> Result<bool, EnvVarError> {
        Ok(!self.targets_of(project, &EnvName::parse(name)?).await?.is_empty())
    }

    async fn targets_of(
        &self,
        project: &ProjectId,
        name: &EnvName,
    ) -> Result<BTreeSet<EnvTarget>, EnvVarError> {
        Ok(self
            .store
            .list(project)
            .await?
            .into_iter()
            .filter(|s| &s.name == name)
            .map(|s| s.target)
            .collect())
    }

    /// Every variable and the environments it has a value for, sorted by name.
    pub async fn list(&self, project: &ProjectId) -> Result<Vec<EnvListing>, EnvVarError> {
        let mut listing: Vec<EnvListing> = Vec::new();
        for stored in self.store.names(project).await? {
            match listing.last_mut() {
                Some(last) if last.name == stored.name => {
                    last.targets.push(stored.target);
                    last.write_only = last.write_only || stored.write_only;
                    last.updated_at = last.updated_at.max(stored.updated_at);
                }
                _ => listing.push(EnvListing {
                    name: stored.name,
                    targets: vec![stored.target],
                    write_only: stored.write_only,
                    updated_at: stored.updated_at,
                }),
            }
        }
        Ok(listing)
    }

    /// Every variable's value in one environment, opened (what `env pull` and builds see).
    pub async fn values(
        &self,
        project: &ProjectId,
        target: EnvTarget,
    ) -> Result<BTreeMap<String, String>, EnvVarError> {
        self.values_for_build(project, target).await
    }

    /// Every sealed value in one environment for builds.
    pub async fn values_for_build(
        &self,
        project: &ProjectId,
        target: EnvTarget,
    ) -> Result<BTreeMap<String, String>, EnvVarError> {
        let mut values = BTreeMap::new();
        for stored in self.store.list(project).await?.into_iter().filter(|s| s.target == target) {
            values.insert(stored.name.to_string(), self.open(project, &stored)?.into_value());
        }
        Ok(values)
    }

    /// Copies variables from `from` into `into`, resealing under the target project (decision 0200).
    /// `keys` empty means every name in the source environment. When `overwrite` is false, existing
    /// names in the target environment are skipped. Dry run changes nothing.
    pub async fn copy_from(
        &self,
        from: &ProjectId,
        into: &ProjectId,
        target: EnvTarget,
        keys: &[String],
        overwrite: bool,
        dry_run: bool,
    ) -> Result<EnvCopy, EnvVarError> {
        let source: Vec<StoredEnv> = self
            .store
            .list(from)
            .await?
            .into_iter()
            .filter(|s| s.target == target)
            .filter(|s| keys.is_empty() || keys.iter().any(|k| k == s.name.as_str()))
            .collect();
        let existing: BTreeSet<EnvName> =
            self.store.list(into).await?.into_iter().filter(|s| s.target == target).map(|s| s.name).collect();
        let mut copied = Vec::new();
        let mut overwritten = Vec::new();
        let mut skipped = Vec::new();
        for stored in source {
            let had = existing.contains(&stored.name);
            if had && !overwrite {
                skipped.push(stored.name);
                continue;
            }
            if !dry_run {
                self.keep(into, &stored.name, &self.open(from, &stored)?, stored.write_only).await?;
            }
            if had {
                overwritten.push(stored.name);
            } else {
                copied.push(stored.name);
            }
        }
        Ok(EnvCopy { copied, overwritten, skipped })
    }
}

#[cfg(test)]
#[path = "env_vars_tests.rs"]
mod tests;
