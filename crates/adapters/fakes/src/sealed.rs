//! The sealed values each memory store keeps (decision 0176): each store gives its own kind alone, in its map's order,
//! and seals again under its own lock, so the compare and the set are one step.

use std::collections::BTreeMap;
use std::ops::Bound;

use weft_ports::{SealedAt, SealedKind, SealedStoreError, SealedValue, SealedValues};

use crate::{MemoryClouds, MemoryEnv, MemoryIdempotency, MemoryServers, MemoryStorage, lock};

/// Up to `limit` values of `map` after the key `after`, those `value` gives one for.
fn page<K: Ord, V>(
    map: &BTreeMap<K, V>,
    after: Option<K>,
    limit: usize,
    value: impl Fn(&K, &V) -> Option<SealedValue>,
) -> Vec<SealedValue> {
    let from = after.map_or(Bound::Unbounded, Bound::Excluded);
    map.range((from, Bound::Unbounded)).filter_map(|(key, held)| value(key, held)).take(limit).collect()
}

/// Puts `now` in `held` if it is still `was`.
fn swap(held: Option<&mut Vec<u8>>, was: &[u8], now: &[u8]) -> bool {
    match held {
        Some(sealed) if sealed.as_slice() == was => {
            *sealed = now.to_vec();
            true
        }
        _ => false,
    }
}

impl SealedValues for MemoryEnv {
    async fn sealed(
        &self,
        kind: SealedKind,
        after: Option<&SealedAt>,
        limit: usize,
    ) -> Result<Vec<SealedValue>, SealedStoreError> {
        let after = match after {
            None => None,
            Some(SealedAt::Variable { project, name, target }) => {
                Some((project.clone(), name.clone(), *target))
            }
            Some(_) => return Ok(Vec::new()),
        };
        if kind != SealedKind::Variables {
            return Ok(Vec::new());
        }
        Ok(page(&lock(&self.values), after, limit, |(project, name, target), stored| {
            let at = SealedAt::Variable { project: project.clone(), name: name.clone(), target: *target };
            Some(SealedValue { at, sealed: stored.sealed.clone() })
        }))
    }

    async fn reseal(&self, value: &SealedValue, now: &[u8]) -> Result<bool, SealedStoreError> {
        let SealedAt::Variable { project, name, target } = &value.at else { return Ok(false) };
        let mut values = lock(&self.values);
        let held = values.get_mut(&(project.clone(), name.clone(), *target)).map(|stored| &mut stored.sealed);
        Ok(swap(held, &value.sealed, now))
    }
}

impl SealedValues for MemoryServers {
    async fn sealed(
        &self,
        kind: SealedKind,
        after: Option<&SealedAt>,
        limit: usize,
    ) -> Result<Vec<SealedValue>, SealedStoreError> {
        let after = match after {
            None => None,
            Some(SealedAt::SshKey { server }) => Some(server.clone()),
            Some(_) => return Ok(Vec::new()),
        };
        if kind != SealedKind::SshKeys {
            return Ok(Vec::new());
        }
        Ok(page(&lock(&self.1), after, limit, |server, connection| {
            let key = connection.key.as_ref()?;
            Some(SealedValue {
                at: SealedAt::SshKey { server: server.clone() },
                sealed: key.sealed_key.clone(),
            })
        }))
    }

    async fn reseal(&self, value: &SealedValue, now: &[u8]) -> Result<bool, SealedStoreError> {
        let SealedAt::SshKey { server } = &value.at else { return Ok(false) };
        let mut connections = lock(&self.1);
        let held = connections.get_mut(server).and_then(|connection| connection.key.as_mut());
        Ok(swap(held.map(|key| &mut key.sealed_key), &value.sealed, now))
    }
}

impl SealedValues for MemoryClouds {
    async fn sealed(
        &self,
        kind: SealedKind,
        after: Option<&SealedAt>,
        limit: usize,
    ) -> Result<Vec<SealedValue>, SealedStoreError> {
        let after = match after {
            None => None,
            Some(SealedAt::CloudToken { team, kind }) => Some((team.clone(), *kind)),
            Some(_) => return Ok(Vec::new()),
        };
        if kind != SealedKind::CloudTokens {
            return Ok(Vec::new());
        }
        Ok(page(&lock(&self.accounts), after, limit, |(team, kind), account| {
            let at = SealedAt::CloudToken { team: team.clone(), kind: *kind };
            Some(SealedValue { at, sealed: account.sealed_token.clone() })
        }))
    }

    async fn reseal(&self, value: &SealedValue, now: &[u8]) -> Result<bool, SealedStoreError> {
        let SealedAt::CloudToken { team, kind } = &value.at else { return Ok(false) };
        let mut accounts = lock(&self.accounts);
        let held = accounts.get_mut(&(team.clone(), *kind)).map(|account| &mut account.sealed_token);
        Ok(swap(held, &value.sealed, now))
    }
}

impl SealedValues for MemoryStorage {
    async fn sealed(
        &self,
        kind: SealedKind,
        after: Option<&SealedAt>,
        limit: usize,
    ) -> Result<Vec<SealedValue>, SealedStoreError> {
        let after = match after {
            None => None,
            Some(SealedAt::BucketSecret { team, .. }) => Some(team.clone()),
            Some(_) => return Ok(Vec::new()),
        };
        if kind != SealedKind::BucketSecrets {
            return Ok(Vec::new());
        }
        Ok(page(&lock(&self.connections), after, limit, |team, connection| {
            let at = SealedAt::BucketSecret {
                team: team.clone(),
                place: connection.place.clone(),
                access_key: connection.access_key.clone(),
            };
            Some(SealedValue { at, sealed: connection.sealed_secret.clone() })
        }))
    }

    async fn reseal(&self, value: &SealedValue, now: &[u8]) -> Result<bool, SealedStoreError> {
        let SealedAt::BucketSecret { team, .. } = &value.at else { return Ok(false) };
        let mut connections = lock(&self.connections);
        let held = connections.get_mut(team).map(|connection| &mut connection.sealed_secret);
        Ok(swap(held, &value.sealed, now))
    }
}

impl SealedValues for MemoryIdempotency {
    async fn sealed(
        &self,
        kind: SealedKind,
        after: Option<&SealedAt>,
        limit: usize,
    ) -> Result<Vec<SealedValue>, SealedStoreError> {
        let after = match after {
            None => None,
            Some(SealedAt::Answer { scope, key }) => Some((scope.clone(), key.clone())),
            Some(_) => return Ok(Vec::new()),
        };
        if kind != SealedKind::Answers {
            return Ok(Vec::new());
        }
        Ok(page(&lock(&self.0), after, limit, |(scope, key), record| {
            let (_, body) = record.answer.as_ref()?;
            Some(SealedValue {
                at: SealedAt::Answer { scope: scope.clone(), key: key.clone() },
                sealed: body.clone(),
            })
        }))
    }

    async fn reseal(&self, value: &SealedValue, now: &[u8]) -> Result<bool, SealedStoreError> {
        let SealedAt::Answer { scope, key } = &value.at else { return Ok(false) };
        let mut records = lock(&self.0);
        let held = records.get_mut(&(scope.clone(), key.clone())).and_then(|record| record.answer.as_mut());
        Ok(swap(held.map(|(_, body)| body), &value.sealed, now))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    weft_testkit::sealed_values_contract!(Variables; (MemoryEnv::default(), ()));
    weft_testkit::sealed_values_contract!(SshKeys; (MemoryServers::default(), ()));
    weft_testkit::sealed_values_contract!(CloudTokens; (MemoryClouds::default(), ()));
    weft_testkit::sealed_values_contract!(BucketSecrets; (MemoryStorage::default(), ()));
    weft_testkit::sealed_values_contract!(Answers; (MemoryIdempotency::default(), ()));
}
