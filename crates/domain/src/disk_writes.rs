//! What an app wrote to its server's disk (decision 0082): the files in its own folder that changed after its build
//! was kept there. They are lost when the app moves to another server or a new deploy replaces it, and its replicas
//! on other servers never see them, so every surface warns of them. Caches a runtime fills again by itself (any
//! `.next`, `node_modules` or `__pycache__`) do not count, nor, in an image's root, the folders every system writes as
//! it runs.

use serde::{Deserialize, Serialize};

/// The most places a measure names; its files and bytes count every one.
pub const MOST_PLACES: usize = 5;

/// The longest a place is named, in characters: two folders' names, as Linux lets them be.
const LONGEST_PLACE: usize = 520;

/// Folders, by name at any depth, whose files a runtime makes again by itself wherever it runs.
const CACHES: [&str; 3] = [".next", "node_modules", "__pycache__"];

/// Folders of an image's root that every system writes as it runs.
const SYSTEM: [&[&str]; 6] =
    [&["run"], &["tmp"], &["var", "run"], &["var", "log"], &["var", "cache"], &["var", "tmp"]];

/// What an app's files on its server's disk came to, as measured: how many changed since its build was kept, their
/// size, and where they are.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiskWrites {
    pub files: u64,
    pub bytes: u64,
    /// Where they are, as a person looks for them: each file's folder under the app's own root cut to two levels
    /// (`data/uploads/`), or the file itself at the root (`db.sqlite3`). Sorted, at most `MOST_PLACES`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub places: Vec<String>,
}

impl DiskWrites {
    /// Whether the folder at `path` (its names under the app's own root) is looked in: not a cache, nor in an image's
    /// root (`image`) a folder every system writes.
    #[must_use]
    pub fn looks_in(path: &[&str], image: bool) -> bool {
        let cache = path.last().is_some_and(|name| CACHES.contains(name));
        let system = image && SYSTEM.contains(&path);
        !cache && !system
    }

    /// Counts the file at `path` (its names under the app's own root), of `bytes`.
    pub fn count(&mut self, path: &[&str], bytes: u64) {
        let Some((_, folders)) = path.split_last() else { return };
        self.files += 1;
        self.bytes = self.bytes.saturating_add(bytes);
        let place = if folders.is_empty() {
            path.join("/")
        } else {
            format!("{}/", folders.iter().take(2).copied().collect::<Vec<_>>().join("/"))
        };
        self.name(place);
    }

    /// No file was written.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.files == 0
    }

    /// This measure and `other`'s as one: the same app's on two servers.
    #[must_use]
    pub fn merged(mut self, other: Self) -> Self {
        self.files = self.files.saturating_add(other.files);
        self.bytes = self.bytes.saturating_add(other.bytes);
        for place in other.places {
            self.name(place);
        }
        self
    }

    /// Held to what is kept of a server's word: `MOST_PLACES` places, each named no longer than one can be.
    #[must_use]
    pub fn bounded(self) -> Self {
        let mut held = Self { places: Vec::new(), ..self };
        for place in self.places.into_iter().take(MOST_PLACES) {
            held.name(crate::text::kept_chars(&place, LONGEST_PLACE));
        }
        held
    }

    /// Adds `place` to the places named, keeping the first `MOST_PLACES` in order, whatever order they come in.
    fn name(&mut self, place: String) {
        if let Err(at) = self.places.binary_search(&place) {
            self.places.insert(at, place);
            self.places.truncate(MOST_PLACES);
        }
    }
}

#[cfg(test)]
#[path = "disk_writes_tests.rs"]
mod tests;
