//! An edit of one variable (decision 0200): a value for the environments named, or, with none given, each of them
//! keeping the one it has. A value opened from the store carries the environment it is for and is kept only as that
//! environment's, so production's reaches a preview through `carried_to` alone, which asks what whoever edits
//! reaches: one held to previews could otherwise read production's value where it was copied to.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use weft_domain::{EnvError, EnvName, EnvTarget, ProjectId, Reach, check_env_value};
use weft_ports::{Clock, EnvStore, Sealer, StoredEnv};

use crate::env_vars::{EnvVarError, EnvVars};

/// A value in the clear, and the environment it is for.
pub(crate) struct Opened {
    target: EnvTarget,
    value: String,
}

impl fmt::Debug for Opened {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Opened").field("target", &self.target).finish_non_exhaustive()
    }
}

impl Opened {
    /// The value `target` has, or that someone gives it.
    pub(crate) fn of(target: EnvTarget, value: String) -> Self {
        Self { target, value }
    }

    pub(crate) fn target(&self) -> EnvTarget {
        self.target
    }

    pub(crate) fn value(&self) -> &str {
        &self.value
    }

    pub(crate) fn into_value(self) -> String {
        self.value
    }

    /// The same value for another environment, for someone who reaches the one it comes from: `None` for one held to
    /// previews, of production's.
    fn carried_to(&self, target: EnvTarget, reach: Reach) -> Option<Self> {
        let theirs = self.target == EnvTarget::Preview || reach == Reach::Production;
        theirs.then(|| Self { target, value: self.value.clone() })
    }
}

/// What someone asks of one variable.
#[derive(Clone, Copy)]
pub struct EnvEdit<'a> {
    pub name: &'a str,
    /// The value for every environment named; empty, and each keeps its own.
    pub value: &'a str,
    /// `production`, `preview`, both comma-separated, or empty for both.
    pub targets: &'a str,
    /// Whether an environment not named is left with no value.
    pub only: bool,
    /// What whoever asks reaches of the project.
    pub reach: Reach,
}

impl fmt::Debug for EnvEdit<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("EnvEdit")
            .field("name", &self.name)
            .field("targets", &self.targets)
            .field("only", &self.only)
            .field("reach", &self.reach)
            .finish_non_exhaustive()
    }
}

/// What an edit did, or would do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EnvEdited {
    pub name: EnvName,
    /// The environments named: each has a value once the edit is made.
    pub targets: BTreeSet<EnvTarget>,
    /// Of those, the ones whose value another takes the place of.
    pub replaced: BTreeSet<EnvTarget>,
    /// Of those, the ones that keep the value they have.
    pub unchanged: BTreeSet<EnvTarget>,
    /// The environments not named that had a value and have none now.
    pub removed: BTreeSet<EnvTarget>,
}

impl EnvEdited {
    /// The environments that are not as they were.
    pub fn changed(&self) -> BTreeSet<EnvTarget> {
        self.targets.difference(&self.unchanged).chain(&self.removed).copied().collect()
    }
}

/// An edit worked out and not made: what it does, and each value it writes.
struct Plan {
    edited: EnvEdited,
    writes: Vec<Opened>,
}

impl<S: EnvStore, X: Sealer + ?Sized, C: Clock + ?Sized> EnvVars<'_, S, X, C> {
    /// Makes `edit`. With no value given, an environment it names that has one keeps it, untouched, and one that has
    /// none takes the other environment's.
    pub async fn edit(&self, project: &ProjectId, edit: &EnvEdit<'_>) -> Result<EnvEdited, EnvVarError> {
        let Plan { edited, writes } = self.plan(project, edit).await?;
        for opened in &writes {
            self.keep(project, &edited.name, opened, false).await?;
        }
        // Last, so an edit that moves a value to the other environment and stops halfway has lost nothing.
        for target in &edited.removed {
            let cleared = self.store.unset_target(project, &edited.name, *target).await?;
            if !cleared {
                // Already cleared under another edit: this pass still says it is gone.
            }
        }
        Ok(edited)
    }

    /// What `edit` would do, refused for whatever `edit` would be refused for, and nothing written.
    pub async fn would_edit(
        &self,
        project: &ProjectId,
        edit: &EnvEdit<'_>,
    ) -> Result<EnvEdited, EnvVarError> {
        Ok(self.plan(project, edit).await?.edited)
    }

    async fn plan(&self, project: &ProjectId, edit: &EnvEdit<'_>) -> Result<Plan, EnvVarError> {
        let name = EnvName::parse(edit.name)?;
        check_env_value(edit.value)?;
        let targets = EnvTarget::parse_list(edit.targets)?;
        let stored = self.store.list(project).await?.into_iter().filter(|stored| stored.name == name);
        let had: BTreeMap<EnvTarget, StoredEnv> = stored.map(|stored| (stored.target, stored)).collect();
        let keeps = edit.value.is_empty();
        if keeps && had.is_empty() {
            return Err(EnvVarError::Invalid(EnvError::EmptyValue));
        }
        let (with_one, with_none): (BTreeSet<_>, BTreeSet<_>) =
            targets.iter().copied().partition(|target| had.contains_key(target));
        let left_out = had.keys().copied().filter(|target| !targets.contains(target));
        let removed: BTreeSet<EnvTarget> = left_out.filter(|_| edit.only).collect();
        let out_of_reach = || EnvVarError::OutOfReach(name.clone());
        let mut writes = Vec::new();
        for target in if keeps { &with_none } else { &targets } {
            if keeps {
                // Of two environments, the other is the only one it can come from.
                for other in had.values() {
                    writes.push(
                        self.open(project, other)?
                            .carried_to(*target, edit.reach)
                            .ok_or_else(out_of_reach)?,
                    );
                }
            } else {
                writes.push(Opened::of(*target, edit.value.to_owned()));
            }
        }
        let touches_production = removed.contains(&EnvTarget::Production)
            || writes.iter().any(|w| w.target == EnvTarget::Production);
        if touches_production && edit.reach == Reach::Previews {
            return Err(out_of_reach());
        }
        let (replaced, unchanged) =
            if keeps { (BTreeSet::new(), with_one) } else { (with_one, BTreeSet::new()) };
        Ok(Plan { edited: EnvEdited { name, targets, replaced, unchanged, removed }, writes })
    }
}

#[cfg(test)]
#[path = "env_edit_tests.rs"]
mod tests;
