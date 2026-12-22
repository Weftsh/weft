//! One page kept for each host it is asked at (decision 0148), and what a render at one host means for the others. One
//! that ran because its own answer expired says nothing of theirs, which have ages of their own. One its app asked for,
//! after changing what the page shows, is for them all: what is kept of the page elsewhere goes, so the next visitor
//! there waits for the page as it is now, whatever the router remembers.

use std::path::{Path, PathBuf};
use std::sync::{Arc, PoisonError};

use super::{HOST_DIGITS, PageCache, Tallies, page};

impl PageCache {
    /// Marks stale what [`PageCache::mark`] does, at the host `fresh` was asked at alone.
    pub(crate) async fn mark_at_its_host(&self, dir: &Path, (name, query): (&str, &str), fresh: &Path) {
        self.count(dir, true).await;
        let found = self.kept_of(dir, &page(name, query)).into_iter();
        let stale = found.filter(|file| file != fresh && at_one_host(file, fresh));
        self.marked.lock().unwrap_or_else(PoisonError::into_inner).extend(stale);
    }

    /// Whether the page in `file` is kept under another host, and so was rendered since its fallback was.
    pub(crate) async fn kept_elsewhere(&self, file: &Path) -> bool {
        !self.elsewhere(file).await.is_empty()
    }

    /// Lets go of what is kept of the page in `fresh` under every other host. A render of it on its way there may have
    /// read what the app has changed since: what it answers is not kept either.
    pub(crate) async fn renewed_everywhere(&self, fresh: &Path) {
        {
            let turns = self.turns.lock().unwrap_or_else(PoisonError::into_inner);
            let meanwhile = turns.keys().filter(|file| *file != fresh && of_one_page(file, fresh));
            self.outdated.lock().unwrap_or_else(PoisonError::into_inner).extend(meanwhile.cloned());
        }
        let (kept, tallies) = (self.elsewhere(fresh).await, Arc::clone(&self.tallies));
        let gone = move || kept.iter().for_each(|file| forget(&tallies, file));
        let _none_left = tokio::task::spawn_blocking(gone).await;
    }

    /// The files of the page in `file` as it is kept under what else it was asked with.
    async fn elsewhere(&self, file: &Path) -> Vec<PathBuf> {
        let (Some(dir), Some(page)) = (file.parent(), page_of(file)) else { return Vec::new() };
        self.count(dir, false).await;
        self.kept_of(dir, page).into_iter().filter(|other| other != file).collect()
    }
}

/// Lets go of the answer in `file`: its room first, so that one written there meanwhile may be counted once it is gone,
/// until it is next kept, and is never left there uncounted.
pub(super) fn forget(tallies: &Tallies, file: &Path) {
    if let (Some(dir), Some(name)) = (file.parent(), named(file)) {
        let mut tallies = tallies.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(tally) = tallies.get_mut(dir) {
            tally.bytes = tally.bytes.saturating_sub(tally.answers.remove(name).unwrap_or(0));
        }
    }
    let _gone_already = std::fs::remove_file(file);
}

fn named(file: &Path) -> Option<&str> {
    file.file_name()?.to_str()
}

/// What the names of the files of the page in `file` begin with: its function, query and path.
fn page_of(file: &Path) -> Option<&str> {
    Some(named(file)?.rsplit_once('-')?.0)
}

fn of_one_page(one: &Path, other: &Path) -> bool {
    one.parent() == other.parent() && page_of(one).is_some_and(|page| page_of(other) == Some(page))
}

/// Whether the files `one` and `other` keep answers asked for at one host.
fn at_one_host(one: &Path, other: &Path) -> bool {
    let host = |file| Some(named(file)?.rsplit_once('-')?.1.get(..HOST_DIGITS)?.to_owned());
    host(one).is_some_and(|at| host(other) == Some(at))
}

#[cfg(test)]
#[path = "page_cache_hosts_tests.rs"]
mod tests;
