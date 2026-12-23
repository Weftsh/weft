//! Production's own key, rotated alone (decision 0187): each production build is given the key of the generation its
//! revision records, or of the project's now, which it then records, so every copy of a revision holds one key; jobs
//! are delivered with the key production's revision was given; and a production key is taken only while its
//! generation is the project's (`specs/tla/AppKeys.tla`).

use weft_domain::{AppKey, AppRefused, EnvTarget, ProductionKey, ProjectId, ProjectSlug, RevisionId, TeamId};
use weft_ports::{AppKeyStore, AppKeyStoreError, Clock};

/// The ports production's key needs.
#[derive(Debug)]
pub struct ProductionKeys<'a, K: ?Sized, C: ?Sized> {
    pub store: &'a K,
    pub clock: &'a C,
}

/// A project as its keys name it: its id, under which its generation is kept, and its name, which its keys carry.
#[derive(Debug, Clone, Copy)]
pub struct KeyedProject<'a> {
    pub team: &'a TeamId,
    pub id: &'a ProjectId,
    pub name: &'a ProjectSlug,
}

/// How production's key stands: how many times it was rotated, by whom and when last, and whether the revision
/// production serves holds the key now in use (`None` while production serves nothing).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyStanding {
    pub production: ProductionKey,
    pub held: Option<bool>,
}

impl<K: AppKeyStore + ?Sized, C: Clock + ?Sized> ProductionKeys<'_, K, C> {
    /// The key a build of `revision` for `environment` is given. Production's is of the generation its revision
    /// records, or of the project's now, which it records first, so a revision built again after a rotation holds
    /// the key its first copy holds. A preview's key is never rotated.
    pub async fn for_build(
        &self,
        project: KeyedProject<'_>,
        revision: &RevisionId,
        environment: EnvTarget,
    ) -> Result<AppKey, AppKeyStoreError> {
        let generation = match environment {
            EnvTarget::Production => {
                let now = self.store.production(project.id).await?.generation;
                self.store.give(project.id, revision, now).await?
            }
            EnvTarget::Preview => 0,
        };
        Ok(AppKey { generation, ..crate::app_key(project.team, project.name, environment) })
    }

    /// The key production's jobs are delivered with: the one `serves`, the revision production serves, was given,
    /// which its app holds. A revision with nothing recorded was built before keys were rotated.
    pub async fn for_delivery(
        &self,
        project: KeyedProject<'_>,
        serves: Option<&RevisionId>,
    ) -> Result<AppKey, AppKeyStoreError> {
        let generation = match serves {
            Some(revision) => self.store.given(project.id, revision).await?.unwrap_or(0),
            None => 0,
        };
        Ok(AppKey { generation, ..crate::app_key(project.team, project.name, EnvTarget::Production) })
    }

    /// Whether `key`, which the control plane signed for the project `id`, is still taken: production's only while
    /// its generation is the project's.
    pub async fn check(
        &self,
        id: &ProjectId,
        key: &AppKey,
    ) -> Result<Result<(), AppRefused>, AppKeyStoreError> {
        if key.environment != EnvTarget::Production {
            return Ok(Ok(()));
        }
        Ok(key.current(&self.store.production(id).await?))
    }

    /// Rotates the project's production key, by `by` now: from this answer, every older production key is refused.
    pub async fn rotate(&self, id: &ProjectId, by: &str) -> Result<ProductionKey, AppKeyStoreError> {
        self.store.rotate(id, by, self.clock.now()).await
    }

    /// How production's key stands, with `serves` the revision production serves and what it was made as. One made as a
    /// preview, promoted before decision 0248, holds the previews' key and never production's.
    pub async fn standing(
        &self,
        id: &ProjectId,
        serves: Option<(&RevisionId, EnvTarget)>,
    ) -> Result<KeyStanding, AppKeyStoreError> {
        let production = self.store.production(id).await?;
        let held = match serves {
            Some((_, EnvTarget::Preview)) => Some(false),
            Some((revision, EnvTarget::Production)) => {
                Some(production.held_by(self.store.given(id, revision).await?))
            }
            None => None,
        };
        Ok(KeyStanding { production, held })
    }
}

#[cfg(test)]
#[path = "production_keys_tests.rs"]
mod tests;
