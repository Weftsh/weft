//! Whether the team's bucket answers this server (decision 0169). Every call the agent makes to the bucket goes
//! through `Watched`, which notes how it went by what it asked: one that fails marks that kind of call away, with
//! why, until one of the same kind is answered, so a bucket that refuses only writes does not come and go as reads
//! pass. While any kind is away the agent tries each again once a minute (`probe`), so the bucket reads as back
//! without waiting for a build to send. The agent says why on every claim (`away`); the control plane times it.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::{Arc, Mutex, PoisonError};

use weft_contracts::AgentBucket;
use weft_domain::{BucketArea, ObjectKey};

use crate::Agent;
use crate::shelf::{Held, Shelf};

const MINUTE_MS: u64 = 60_000;

/// What a call asked of the bucket.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Kind {
    Write,
    Read,
    Delete,
    List,
}

impl Kind {
    /// The word the store's errors use for it (`StoreOperation`'s).
    fn word(self) -> &'static str {
        match self {
            Self::Write => "write",
            Self::Read => "read",
            Self::Delete => "delete",
            Self::List => "list",
        }
    }
}

/// Where a reason named its call, once that is taken out: no reason holds it.
const HOLE: &str = "\u{0}";

/// A reason with the call it names taken out, where it is in the store's words ("could not write: ...", "refused to
/// write: ..."); any other reason as it is.
fn shape(why: &str, word: &str) -> String {
    for phrase in ["could not ", "refused to "] {
        let named = format!("{phrase}{word}: ");
        if why.contains(&named) {
            return why.replacen(&named, &format!("{phrase}{HOLE}: "), 1);
        }
    }
    why.to_owned()
}

/// "write", "write or read", "write, read or list".
fn one_of(words: &[&str]) -> String {
    match words.split_last() {
        Some((last, rest)) if !rest.is_empty() => format!("{} or {last}", rest.join(", ")),
        _ => words.concat(),
    }
}

/// The kinds of call the team's bucket last failed, with why, and when they were last tried again.
#[derive(Debug, Default)]
pub(crate) struct BucketWatch {
    /// Which bucket, by where it is and the key's id: another one is watched afresh.
    which: Mutex<Option<String>>,
    away: Mutex<BTreeMap<Kind, String>>,
    /// When the bucket was last tried again, by the agent's clock.
    probed: Mutex<Option<u64>>,
}

impl BucketWatch {
    /// Notes how a call of `kind` went, and hands its outcome back.
    pub(crate) fn saw<T>(&self, kind: Kind, outcome: Result<T, String>) -> Result<T, String> {
        let mut away = self.away.lock().unwrap_or_else(PoisonError::into_inner);
        match &outcome {
            Ok(_) => {
                away.remove(&kind);
            }
            Err(why) => {
                away.insert(kind, why.clone());
            }
        }
        outcome
    }

    /// Why the bucket does not answer this server, or none where every kind of call last tried was answered. Reasons
    /// that differ only in which call the store names are said once, naming each: "the store could not write or
    /// read: ...".
    pub(crate) fn away(&self) -> Option<String> {
        let away = self.away.lock().unwrap_or_else(PoisonError::into_inner);
        let mut said: Vec<(String, Vec<&str>)> = Vec::new();
        for (kind, why) in away.iter() {
            let shape = shape(why, kind.word());
            match said.iter_mut().find(|(seen, _)| *seen == shape) {
                Some((_, words)) => words.push(kind.word()),
                None => said.push((shape, vec![kind.word()])),
            }
        }
        let reasons: Vec<String> =
            said.iter().map(|(shape, words)| shape.replacen(HOLE, &one_of(words), 1)).collect();
        (!reasons.is_empty()).then(|| reasons.join("; "))
    }

    /// Notes which bucket the control plane names now, none where the team has none. Another than the last is
    /// watched afresh: what the last one refused says nothing of it.
    pub(crate) fn names(&self, bucket: Option<&AgentBucket>) {
        let which = bucket.map(|b| format!("{} {} {} {}", b.endpoint, b.bucket, b.prefix, b.access_key_id));
        let mut last = self.which.lock().unwrap_or_else(PoisonError::into_inner);
        if *last != which {
            *last = which;
            self.away.lock().unwrap_or_else(PoisonError::into_inner).clear();
            *self.probed.lock().unwrap_or_else(PoisonError::into_inner) = None;
        }
    }

    /// Whether the bucket is away and a minute has passed since it was last tried again, marking now as the last.
    fn probe_due(&self, now: u64) -> bool {
        if self.away.lock().unwrap_or_else(PoisonError::into_inner).is_empty() {
            return false;
        }
        let mut probed = self.probed.lock().unwrap_or_else(PoisonError::into_inner);
        if probed.is_some_and(|at| now.saturating_sub(at) < MINUTE_MS) {
            return false;
        }
        *probed = Some(now);
        true
    }
}

/// A bucket whose every call is noted in its watch.
pub(crate) struct Watched {
    pub(crate) shelf: Arc<dyn Shelf>,
    pub(crate) watch: Arc<BucketWatch>,
}

impl Shelf for Watched {
    fn put_file(&self, key: &ObjectKey, from: &Path) -> Result<(), String> {
        self.watch.saw(Kind::Write, self.shelf.put_file(key, from))
    }

    fn get_file(&self, key: &ObjectKey, to: &Path, most: u64) -> Result<Held<()>, String> {
        self.watch.saw(Kind::Read, self.shelf.get_file(key, to, most))
    }

    fn put(&self, key: &ObjectKey, bytes: Vec<u8>) -> Result<(), String> {
        self.watch.saw(Kind::Write, self.shelf.put(key, bytes))
    }

    fn get(&self, key: &ObjectKey, most: u64) -> Result<Held, String> {
        self.watch.saw(Kind::Read, self.shelf.get(key, most))
    }

    fn delete(&self, key: &ObjectKey) -> Result<(), String> {
        self.watch.saw(Kind::Delete, self.shelf.delete(key))
    }

    fn list(&self, prefix: &str) -> Result<Vec<ObjectKey>, String> {
        self.watch.saw(Kind::List, self.shelf.list(prefix))
    }
}

/// Tries every kind of call once: writes a probe of this server's under `cache/`, reads it back, deletes it and
/// lists where it was. The bucket's own check when it was connected does the same (`weft_application`).
pub(crate) fn probe(bucket: &dyn Shelf, server: &str) {
    let Ok(key) = ObjectKey::new(BucketArea::Cache, &format!("weft-probe-{server}")) else { return };
    let _ = bucket.put(&key, b"weft".to_vec());
    let _ = bucket.get(&key, 4);
    let _ = bucket.delete(&key);
    let _ = bucket.list(key.as_str());
}

impl Agent {
    /// Once a minute while the team's bucket is away, on a thread of its own, tries it again.
    pub(crate) fn watch_bucket(&self) {
        if !self.client.bucket_watch().probe_due(self.apps.now().as_millis()) {
            return;
        }
        let Ok(Some(bucket)) = self.bucket_now() else { return };
        let server = self.config.server.as_str().to_owned();
        self.beside.start(move || bucket.probe(&server));
    }
}

#[cfg(test)]
#[path = "bucket_watch_tests.rs"]
mod tests;
