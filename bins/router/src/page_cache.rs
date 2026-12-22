//! Where the router keeps a prerendered function's answers (decision 0148): one file per answer under
//! `<data>/page-cache/<project>/<revision>/`, named by the digests of its key ([`Key`]), holding a line of JSON (the key,
//! the status, the headers and when its render started) and then the body, each written whole (`whole`). A revision keeps
//! at most [`MOST_ANSWERS`] answers and [`MOST_BYTES`] of them, none over [`LARGEST`]: past that, answers are served
//! and not kept, so query strings that each make a new key cannot fill the server's disk. And the turns that let one
//! render of a key run at a time, and the marks a group's render leaves on the rest of its group.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::ffi::OsStr;
use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use serde::{Deserialize, Serialize};
use tokio::sync::{Mutex as KeyLock, OwnedMutexGuard};
use weft_adapter_crypto::RandomTokens;
use weft_contracts::Upstreams;
use weft_domain::{CanonicalPath, kept_header, kept_status};
use weft_ports::Tokens;

use crate::rounds::Revisions;

#[path = "page_cache_hosts.rs"]
mod hosts;

/// The most answers one revision keeps.
pub(crate) const MOST_ANSWERS: usize = 10_000;

/// The most bytes of answers one revision keeps.
pub(crate) const MOST_BYTES: u64 = 512 * 1024 * 1024;

/// The largest body an answer is kept with.
pub(crate) const LARGEST: usize = 8 * 1024 * 1024;

/// What an answer is kept by, and all that its render is given of the visitor's request: so what one visitor asked for,
/// or how they wrote it, never decides what a visitor who asks for something else is sent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Key {
    /// The function.
    pub(crate) name: String,
    /// What of the query it is kept by (`Prerender::query_key`).
    pub(crate) query: String,
    /// The path asked for, in its one spelling: a route may lead many to one function.
    pub(crate) path: CanonicalPath,
    /// The host asked for.
    pub(crate) host: String,
    /// Every header the render is given, written out (`Admitted::kept_head`): on disk by its digest alone.
    pub(crate) given: String,
}

/// How many digits of the host's digest the last part of a file's name begins with, before those of the headers'.
const HOST_DIGITS: usize = 16;

impl fmt::Display for Key {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} {}?{}", self.path.as_str(), self.name, self.query)?;
        if self.given.is_empty() { Ok(()) } else { write!(f, " {} {}", self.host, digest(&self.given)) }
    }
}

impl Key {
    /// The file its answer is kept in, in `dir`: the digest of the function and query, which a mark finds it by, that of
    /// the path, and those of the host and the headers, short of whole to leave the name one a file may have.
    pub(crate) fn file(&self, dir: &Path) -> PathBuf {
        let (page, path) = (page(&self.name, &self.query), digest(self.path.as_str()));
        let (host, given) = (digest(&self.host), digest(&self.given));
        dir.join(format!("{page}-{path}-{host:.HOST_DIGITS$}{given:.HOST_DIGITS$}"))
    }
}

/// How the names of the files of one function's answers to one query start.
fn page(name: &str, query: &str) -> String {
    digest(&format!("{name}?{query}"))
}

fn digest(text: &str) -> String {
    let digest = RandomTokens.digest(text);
    digest.strip_prefix("sha256:").unwrap_or(&digest).to_owned()
}

/// One kept answer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Answer {
    /// Its [`Key`], written out.
    pub(crate) key: String,
    pub(crate) status: u16,
    pub(crate) headers: Vec<(String, String)>,
    /// When the render that made it started, in milliseconds on the router's clock.
    pub(crate) rendered_ms: u64,
    #[serde(skip)]
    pub(crate) body: Vec<u8>,
}

/// What one revision's cache holds, and whether the router's log has said it is full.
#[derive(Debug, Default, Clone)]
struct Tally {
    /// The names of its answers' files, and the bytes of each.
    answers: BTreeMap<String, u64>,
    /// The bytes of them all.
    bytes: u64,
    said: bool,
}

/// The answers' turns, marks and tallies, shared by every request.
#[derive(Debug, Default)]
pub(crate) struct PageCache {
    /// A lock per answer's file, while anyone holds or waits for its turn.
    turns: Turns,
    /// The answers a group's render marked stale, until they are kept again.
    marked: Mutex<HashSet<PathBuf>>,
    /// The pages on their way that their app has asked for again since, at another host: what they answer is not kept.
    outdated: Arc<Mutex<HashSet<PathBuf>>>,
    /// Each revision's folder, once counted.
    tallies: Tallies,
}

type Tallies = Arc<Mutex<HashMap<PathBuf, Tally>>>;
type Turns = Arc<Mutex<HashMap<PathBuf, Arc<KeyLock<()>>>>>;

/// The room taken for a file about to be written, given back when dropped unless the file was: held by the write
/// itself, which ends on its own thread whether or not the visitor it was rendered for has left meanwhile.
#[derive(Debug)]
struct Room {
    tallies: Tallies,
    dir: PathBuf,
    /// The file's name.
    name: String,
    /// The bytes of the file it goes in place of; none: a new answer.
    old: Option<u64>,
    /// The turn it was rendered in, which lasts until it is written.
    turn: Turn,
    written: bool,
}

impl Room {
    /// Writes `bytes` to the file, which has the room from then on; whether it is kept. It is not where its app has
    /// asked for the page again since, which is looked at once it is written: whoever asks later removes it itself.
    fn fill(mut self, bytes: &[u8]) -> bool {
        let Held { file, outdated, .. } = &*self.turn.0;
        self.written = crate::whole::write(file, bytes).is_ok();
        if !self.written {
            eprintln!("cannot keep a prerendered answer in {}", file.display());
            return false;
        }
        let outdated = outdated.lock().unwrap_or_else(PoisonError::into_inner).contains(file);
        if outdated {
            hosts::forget(&self.tallies, file);
        }
        !outdated
    }
}

impl Drop for Room {
    fn drop(&mut self) {
        if self.written {
            return;
        }
        let mut tallies = self.tallies.lock().unwrap_or_else(PoisonError::into_inner);
        // None once its revision was let go of (`keep_only`): it is counted afresh if it is ever asked for again.
        let Some(tally) = tallies.get_mut(&self.dir) else { return };
        // Nor once the answer it goes in place of was let go of, and its room with it.
        let Some(taken) = tally.answers.remove(&self.name) else { return };
        tally.bytes = tally.bytes.saturating_sub(taken).saturating_add(self.old.unwrap_or(0));
        if let Some(old) = self.old {
            tally.answers.insert(self.name.clone(), old);
        }
    }
}

/// The one render of a key that may run now; the next waits until it is dropped, and what it keeps is written.
#[derive(Debug, Clone)]
pub(crate) struct Turn(Arc<Held>);

#[derive(Debug)]
struct Held {
    turns: Turns,
    outdated: Arc<Mutex<HashSet<PathBuf>>>,
    file: PathBuf,
    lock: Arc<KeyLock<()>>,
    guard: Option<OwnedMutexGuard<()>>,
}

impl Drop for Held {
    fn drop(&mut self) {
        drop(self.guard.take());
        let mut turns = self.turns.lock().unwrap_or_else(PoisonError::into_inner);
        // Every clone of the lock is made under `turns`: the map's and this one alone mean nobody waits.
        if Arc::strong_count(&self.lock) == 2 {
            turns.remove(&self.file);
            self.outdated.lock().unwrap_or_else(PoisonError::into_inner).remove(&self.file);
        }
    }
}

impl Held {
    /// The turn, now that `guard` is its own. What was asked for before it begins, it renders.
    fn begun(mut self, guard: OwnedMutexGuard<()>) -> Turn {
        self.guard = Some(guard);
        self.outdated.lock().unwrap_or_else(PoisonError::into_inner).remove(&self.file);
        Turn(Arc::new(self))
    }
}

impl PageCache {
    /// A place in the wait for `file`'s turn, given up when dropped.
    fn place(&self, file: &Path) -> Held {
        let mut turns = self.turns.lock().unwrap_or_else(PoisonError::into_inner);
        let lock = Arc::clone(turns.entry(file.to_owned()).or_default());
        let (turns, outdated) = (Arc::clone(&self.turns), Arc::clone(&self.outdated));
        Held { turns, outdated, file: file.to_owned(), lock, guard: None }
    }

    /// The turn to render `file`'s answer, once no other render of it runs.
    pub(crate) async fn wait_turn(&self, file: &Path) -> Turn {
        let place = self.place(file);
        let guard = Arc::clone(&place.lock).lock_owned().await;
        place.begun(guard)
    }

    /// The turn to render `file`'s answer, if no other render of it runs.
    pub(crate) fn try_turn(&self, file: &Path) -> Option<Turn> {
        let place = self.place(file);
        let guard = Arc::clone(&place.lock).try_lock_owned().ok()?;
        Some(place.begun(guard))
    }

    /// Lets go of the marks and tallies of the revisions not among `revisions`, and of each answer still marked: with
    /// its mark alone gone, a rollback to its revision would find a stale answer and take it for a fresh one.
    pub(crate) fn keep_only(&self, revisions: &Revisions) {
        let kept = |dir: &Path| {
            let mut names = dir.components().rev().filter_map(|name| name.as_os_str().to_str());
            let (revision, project) = (names.next(), names.next());
            project
                .zip(revision)
                .is_some_and(|(project, revision)| revisions.keep(&Upstreams::key(project, revision)))
        };
        self.tallies.lock().unwrap_or_else(PoisonError::into_inner).retain(|dir, _| kept(dir));
        let let_go = |file: &PathBuf| !file.parent().is_some_and(kept);
        let stale: Vec<PathBuf> =
            self.marked.lock().unwrap_or_else(PoisonError::into_inner).extract_if(let_go).collect();
        for file in stale {
            let _gone_already = std::fs::remove_file(file);
        }
    }

    pub(crate) fn marked(&self, file: &Path) -> bool {
        self.marked.lock().unwrap_or_else(PoisonError::into_inner).contains(file)
    }

    /// Marks stale the answers `dir` keeps of the function `name` for `query`, at every path, but the one in `fresh`.
    pub(crate) async fn mark(&self, dir: &Path, (name, query): (&str, &str), fresh: &Path) {
        self.count(dir, true).await;
        let stale = self.kept_of(dir, &page(name, query)).into_iter().filter(|file| file != fresh);
        self.marked.lock().unwrap_or_else(PoisonError::into_inner).extend(stale);
    }

    /// The files `dir` keeps, as last counted, whose names begin with `page`.
    fn kept_of(&self, dir: &Path, page: &str) -> Vec<PathBuf> {
        let tallies = self.tallies.lock().unwrap_or_else(PoisonError::into_inner);
        let kept = tallies.get(dir).into_iter().flat_map(|tally| tally.answers.range(page.to_owned()..));
        kept.map(|(name, _)| name)
            .take_while(|name| name.starts_with(page))
            .map(|name| dir.join(name))
            .collect()
    }

    /// The answer kept in `file` for `key`, if it is one.
    pub(crate) async fn read(file: &Path, key: &Key) -> Option<Answer> {
        let bytes = tokio::fs::read(file).await.ok()?;
        let (line, body) = bytes.split_at(bytes.iter().position(|byte| *byte == b'\n')?);
        let mut answer: Answer = serde_json::from_slice(line).ok()?;
        if answer.key != key.to_string() || !kept_status(answer.status) {
            return None;
        }
        answer.headers.retain(|(name, _)| kept_header(name));
        answer.body = body.get(1..).unwrap_or_default().to_vec();
        Some(answer)
    }

    /// Keeps `answer` in the file whose `turn` this is, unless its revision has kept all it may; whether it was kept.
    pub(crate) async fn keep(&self, turn: &Turn, answer: &Answer) -> bool {
        let file = &turn.0.file;
        let (Some(dir), Some(name)) = (file.parent(), file.file_name().and_then(OsStr::to_str)) else {
            return false;
        };
        if answer.body.len() > LARGEST {
            return false;
        }
        let Ok(mut bytes) = serde_json::to_vec(answer) else { return false };
        bytes.push(b'\n');
        bytes.extend_from_slice(&answer.body);
        self.count(dir, tokio::fs::metadata(file).await.is_ok()).await;
        let new = u64::try_from(bytes.len()).unwrap_or(u64::MAX);
        let Some(room) = self.take(turn, (dir, name), new) else { return false };
        let kept = tokio::task::spawn_blocking(move || room.fill(&bytes)).await.unwrap_or(false);
        if kept {
            self.marked.lock().unwrap_or_else(PoisonError::into_inner).remove(file);
        }
        kept
    }

    /// Counts what `dir` holds, the first time it is asked: answers the agent brought back from the bucket included. One
    /// a release before Weft kept answers by their host left, which none of its names finds, makes room. Again once the
    /// folder is gone, which this makes: the agent removes those of revisions no longer routed when the disk runs short,
    /// and one routed again would keep nothing, counted as full of what is not there. An answer already in its place,
    /// `there`, says that it is not gone.
    async fn count(&self, dir: &Path, there: bool) {
        let counted = self.tallies.lock().unwrap_or_else(PoisonError::into_inner).contains_key(dir);
        if counted && (there || tokio::fs::metadata(dir).await.is_ok()) {
            return;
        }
        let at = dir.to_owned();
        let tally = tokio::task::spawn_blocking(move || {
            // Where it cannot be made, no answer can be kept either, and that is said.
            let _ = std::fs::create_dir_all(&at);
            let mut tally = Tally::default();
            for entry in std::fs::read_dir(at).into_iter().flatten().flatten() {
                let name = entry.file_name().to_string_lossy().into_owned();
                if name.starts_with('.') {
                    continue;
                }
                if name.split('-').count() != 3 {
                    let _ = std::fs::remove_file(entry.path());
                } else if let Ok(kept) = entry.metadata() {
                    tally.bytes = tally.bytes.saturating_add(kept.len());
                    tally.answers.insert(name, kept.len());
                }
            }
            tally
        });
        let tally = tally.await.unwrap_or_default();
        let mut tallies = self.tallies.lock().unwrap_or_else(PoisonError::into_inner);
        if counted {
            tallies.insert(dir.to_owned(), tally);
        } else {
            tallies.entry(dir.to_owned()).or_insert(tally);
        }
    }

    /// Takes room for `new` bytes in the file `name`, in place of what it holds, if there is any.
    fn take(&self, turn: &Turn, (dir, name): (&Path, &str), new: u64) -> Option<Room> {
        let mut tallies = self.tallies.lock().unwrap_or_else(PoisonError::into_inner);
        let tally = tallies.entry(dir.to_owned()).or_default();
        let old = tally.answers.get(name).copied();
        let answers = tally.answers.len() + usize::from(old.is_none());
        let bytes = tally.bytes.saturating_sub(old.unwrap_or(0)).saturating_add(new);
        if answers > MOST_ANSWERS || bytes > MOST_BYTES {
            if !tally.said {
                tally.said = true;
                eprintln!(
                    "{} keeps {MOST_ANSWERS} prerendered answers and {} MB of them at most: answers past that are served, not kept",
                    dir.display(),
                    MOST_BYTES / 1024 / 1024
                );
            }
            return None;
        }
        tally.answers.insert(name.to_owned(), new);
        tally.bytes = bytes;
        let (tallies, name) = (Arc::clone(&self.tallies), name.to_owned());
        Some(Room { tallies, dir: dir.to_owned(), name, old, turn: turn.clone(), written: false })
    }
}

#[cfg(test)]
#[path = "page_cache_tests.rs"]
mod tests;
