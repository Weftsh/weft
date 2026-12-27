//! Idempotency keys in memory: one lock around the map, so taking a key is atomic.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Mutex;

use weft_domain::Timestamp;
use weft_ports::{IdempotencyStore, IdempotencyStoreError, Taken};

use crate::lock;

#[derive(Debug, Clone)]
pub(crate) struct Record {
    fingerprint: String,
    taken_at: Timestamp,
    pub(crate) answer: Option<(u16, Vec<u8>)>,
}

#[derive(Debug, Default)]
pub struct MemoryIdempotency(
    pub(crate) Mutex<BTreeMap<(String, String), Record>>,
    /// The keys that cannot be taken (`MemoryIdempotency::fail_take`).
    Mutex<BTreeSet<String>>,
);

impl MemoryIdempotency {
    /// Makes every later `take` of `key` fail (`true`), or work again (`false`), in any scope.
    pub fn fail_take(&self, key: &str, failing: bool) {
        let mut untaken = lock(&self.1);
        if failing {
            untaken.insert(key.to_owned())
        } else {
            untaken.remove(key)
        };
    }
}

impl IdempotencyStore for MemoryIdempotency {
    async fn take(
        &self,
        scope: &str,
        key: &str,
        fingerprint: &str,
        now: Timestamp,
        expired_before: Timestamp,
    ) -> Result<Taken, IdempotencyStoreError> {
        if lock(&self.1).contains(key) {
            return Err(IdempotencyStoreError::Unavailable("the fake keys were told to fail".to_owned()));
        }
        let mut records = lock(&self.0);
        records.retain(|(whose, _), record| whose != scope || record.taken_at >= expired_before);
        let id = (scope.to_owned(), key.to_owned());
        match records.get(&id) {
            Some(record) => Ok(match &record.answer {
                None => Taken::InFlight,
                Some((status, body)) => Taken::Answered {
                    fingerprint: record.fingerprint.clone(),
                    status: *status,
                    sealed_body: body.clone(),
                },
            }),
            None => {
                records
                    .insert(id, Record { fingerprint: fingerprint.to_owned(), taken_at: now, answer: None });
                Ok(Taken::Fresh)
            }
        }
    }

    async fn taken(
        &self,
        scope: &str,
        keys: &[String],
        expired_before: Timestamp,
    ) -> Result<BTreeSet<String>, IdempotencyStoreError> {
        let records = lock(&self.0);
        let taken = |key: &&String| {
            let record = records.get(&(scope.to_owned(), (*key).clone()));
            record.is_some_and(|record| record.taken_at >= expired_before)
        };
        Ok(keys.iter().filter(taken).cloned().collect())
    }

    async fn answer(
        &self,
        scope: &str,
        key: &str,
        status: u16,
        sealed_body: Vec<u8>,
    ) -> Result<(), IdempotencyStoreError> {
        if let Some(record) = lock(&self.0).get_mut(&(scope.to_owned(), key.to_owned())) {
            record.answer = Some((status, sealed_body));
        }
        Ok(())
    }

    async fn give_back(&self, scope: &str, key: &str) -> Result<(), IdempotencyStoreError> {
        let mut records = lock(&self.0);
        let id = (scope.to_owned(), key.to_owned());
        if records.get(&id).is_some_and(|record| record.answer.is_none()) {
            records.remove(&id);
        }
        Ok(())
    }

    async fn forget_before(&self, at: Timestamp) -> Result<u64, IdempotencyStoreError> {
        let mut records = lock(&self.0);
        let before = records.len();
        records.retain(|_, record| record.taken_at >= at);
        Ok(u64::try_from(before - records.len()).unwrap_or(u64::MAX))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    weft_testkit::idempotency_store_contract!((MemoryIdempotency::default(), ()));
}
