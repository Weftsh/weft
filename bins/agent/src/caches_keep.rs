//! What one revision's caches send to the team's bucket, and take back from it (decision 0106). Each area keeps a
//! revision's files under `<area>/<project>/<revision>/<place>/<path>`, listed with their sizes and when they changed
//! in `<area>/<project>/<revision>/manifest.json`. A manifest is read again just before it is written and only what
//! changed here is applied to it, so two servers that briefly run the same revision (an app moving) lose nothing of
//! each other's.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use weft_domain::{BucketArea, ObjectKey};
use weft_folders::Folder;

use crate::caches_files;
use crate::shelf::Shelf;

/// The areas a revision's caches are kept in.
pub(crate) const AREAS: [BucketArea; 2] = [BucketArea::ImageCache, BucketArea::Isr];
/// The most files of one revision's caches the bucket keeps.
pub(crate) const MOST_FILES: usize = 4_000;
/// The most bytes of them.
pub(crate) const MOST_BYTES: u64 = 256 * 1024 * 1024;
/// The largest one of them may be.
pub(crate) const LARGEST: u64 = 32 * 1024 * 1024;
/// The most entries one walk of a folder looks at.
const MOST_ENTRIES: usize = 50_000;
/// How many files are fetched at once when a revision's caches are put back.
const FETCHERS: usize = 8;

/// One folder of an app's caches on this server, and where it is kept in the bucket.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Place {
    pub(crate) area: BucketArea,
    /// Its name in its area's keys and manifest: `router` (in either area), `next`, `fetch-cache`, `app` or `pages`.
    pub(crate) name: &'static str,
    /// A folder Weft made, with no link in its path.
    pub(crate) base: PathBuf,
    /// The cache's folder in `base`, `/` between its parts.
    pub(crate) under: String,
    /// Files that last changed by this time (milliseconds since 1970) are the build's own: not sent, unless the
    /// bucket keeps them already.
    pub(crate) since: Option<u64>,
}

impl Place {
    /// The cache's folder, opened: an error where the app has none, or has a link on the way to it.
    fn folder(&self) -> std::io::Result<Folder> {
        Folder::open(&self.base)?.folder(&self.under)
    }
}

/// What a manifest says of one file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Kept {
    pub(crate) size: u64,
    /// When it last changed where it was made, in milliseconds since 1970.
    pub(crate) modified: u64,
}

/// What the bucket keeps of one revision's caches in one area, each file by `<place>/<path>`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Manifest {
    pub(crate) files: BTreeMap<String, Kept>,
}

/// What this server knows the bucket keeps of one revision, by area, what it changed since it last said so, and
/// which of the files it has had here: only those it removes from the bucket when they go, never another server's.
#[derive(Debug, Default)]
pub(crate) struct Known {
    read: bool,
    kept: BTreeMap<BucketArea, Manifest>,
    changed: BTreeMap<BucketArea, BTreeMap<String, Option<Kept>>>,
    had: BTreeSet<String>,
}

impl Known {
    fn has(&self, area: BucketArea, name: &str) -> Option<Kept> {
        self.kept.get(&area).and_then(|manifest| manifest.files.get(name).copied())
    }

    fn change(&mut self, area: BucketArea, name: String, to: Option<Kept>) {
        let files = &mut self.kept.entry(area).or_default().files;
        match to {
            Some(kept) => files.insert(name.clone(), kept),
            None => files.remove(&name),
        };
        self.changed.entry(area).or_default().insert(name, to);
    }

    /// Counts what this server put back as had here, so the bucket follows what its app then removes of it.
    pub(crate) fn took(&mut self, names: impl IntoIterator<Item = String>) {
        self.had.extend(names);
    }

    fn totals(&self) -> (usize, u64) {
        let files = self.kept.values().flat_map(|manifest| manifest.files.values());
        files.fold((0, 0), |(count, bytes), kept| (count + 1, bytes.saturating_add(kept.size)))
    }
}

/// What one pass did.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Sent {
    pub(crate) files: usize,
    pub(crate) removed: usize,
    /// Some files were left on this server: the bucket keeps no more of the revision's caches.
    pub(crate) over: bool,
}

/// Sends what changed in `places` since the bucket last kept it, removes what is gone from them, and says so in the
/// manifests. A file the bucket does not keep yet is sent only if it changed after its place's `since`.
pub(crate) fn keep(
    bucket: &dyn Shelf,
    (project, revision): (&str, &str),
    places: &[Place],
    known: &mut Known,
) -> Result<Sent, String> {
    if !known.read {
        for area in AREAS {
            known.kept.insert(area, read(bucket, &manifest_key(area, project, revision)?)?);
        }
        known.read = true;
    }
    let mut sent = Sent::default();
    let (mut files, mut bytes) = known.totals();
    for place in places {
        let Ok(folder) = place.folder() else { continue };
        let (found, whole) = caches_files::walk(&folder, MOST_ENTRIES);
        let mut seen = BTreeSet::new();
        for file in found {
            let name = format!("{}/{}", place.name, file.path);
            let Ok(key) = file_key(place.area, project, revision, &name) else { continue };
            seen.insert(name.clone());
            known.had.insert(name.clone());
            let before = known.has(place.area, &name);
            if before.is_some_and(|kept| kept.size == file.size && kept.modified == file.modified)
                || before.is_none() && place.since.is_some_and(|since| file.modified <= since)
                || file.size > LARGEST
            {
                continue;
            }
            let more = usize::from(before.is_none());
            let was = before.map_or(0, |kept| kept.size);
            if files + more > MOST_FILES || bytes.saturating_sub(was).saturating_add(file.size) > MOST_BYTES {
                sent.over = true;
                continue;
            }
            let Ok(contents) = folder.read(&file.path, LARGEST) else { continue };
            let size = u64::try_from(contents.len()).unwrap_or(u64::MAX);
            bucket.put(&key, contents)?;
            (files, bytes) = (files + more, bytes.saturating_sub(was).saturating_add(size));
            known.change(place.area, name, Some(Kept { size, modified: file.modified }));
            sent.files += 1;
        }
        // A walk cut short says nothing of what it did not reach, nor one of a folder that went as it was walked.
        if !whole || place.folder().is_err() {
            continue;
        }
        let prefix = format!("{}/", place.name);
        let kept = known.kept.get(&place.area).map(|manifest| &manifest.files);
        let gone: Vec<(String, u64)> = kept
            .into_iter()
            .flatten()
            .filter(|(name, _)| {
                name.starts_with(&prefix) && known.had.contains(*name) && !seen.contains(*name)
            })
            .map(|(name, kept)| (name.clone(), kept.size))
            .collect();
        for (name, size) in gone {
            if let Ok(key) = file_key(place.area, project, revision, &name) {
                bucket.delete(&key)?;
            }
            known.had.remove(&name);
            known.change(place.area, name, None);
            (files, bytes) = (files.saturating_sub(1), bytes.saturating_sub(size));
            sent.removed += 1;
        }
    }
    say(bucket, (project, revision), known)?;
    Ok(sent)
}

/// Writes each manifest this server changed: as the bucket has it now, with this server's changes on top.
fn say(bucket: &dyn Shelf, (project, revision): (&str, &str), known: &mut Known) -> Result<(), String> {
    for area in AREAS {
        let Some(changed) = known.changed.get(&area).filter(|changed| !changed.is_empty()) else { continue };
        let key = manifest_key(area, project, revision)?;
        let mut manifest = read(bucket, &key)?;
        for (name, to) in changed {
            match to {
                Some(kept) => manifest.files.insert(name.clone(), *kept),
                None => manifest.files.remove(name),
            };
        }
        bucket.put(&key, serde_json::to_vec(&manifest).map_err(|e| e.to_string())?)?;
        known.kept.insert(area, manifest);
        known.changed.remove(&area);
    }
    Ok(())
}

/// What putting a revision's caches back did.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct PutBack {
    pub(crate) files: usize,
    /// Each file put back, by `<place>/<path>`.
    pub(crate) names: BTreeSet<String>,
    pub(crate) failed: usize,
    /// Why the first that failed did.
    pub(crate) reason: Option<String>,
}

/// Puts back into `places` what the bucket keeps of the revision's caches, each file as it was when it was sent
/// (its size checked, and when it last changed kept), a few at a time. What its manifest names outside `places`, or
/// beyond what the bucket keeps of a revision, is left.
pub(crate) fn put_back(
    bucket: &dyn Shelf,
    (project, revision): (&str, &str),
    places: &[Place],
) -> Result<PutBack, String> {
    let mut wanted = Vec::new();
    let (mut files, mut bytes) = (0, 0_u64);
    for area in AREAS {
        let manifest = read(bucket, &manifest_key(area, project, revision)?)?;
        for (name, kept) in manifest.files {
            let Some((place, path)) = name.split_once('/') else { continue };
            let Some(place) = places.iter().find(|p| p.area == area && p.name == place) else { continue };
            // A key is only made of plain names: nothing it names can climb out of the place.
            let Ok(key) = file_key(area, project, revision, &name) else { continue };
            if kept.size > LARGEST || files + 1 > MOST_FILES || bytes.saturating_add(kept.size) > MOST_BYTES {
                continue;
            }
            (files, bytes) = (files + 1, bytes.saturating_add(kept.size));
            wanted.push((name.clone(), key, place, format!("{}/{path}", place.under), kept));
        }
    }
    let share = wanted.len().div_ceil(FETCHERS).max(1);
    let outcomes: Vec<Result<String, String>> = std::thread::scope(|scope| {
        let fetching: Vec<_> = wanted
            .chunks(share)
            .map(|some| {
                scope.spawn(move || {
                    some.iter()
                        .map(|(name, key, place, path, kept)| {
                            fetch(bucket, key, place, path, *kept).map(|()| name.clone())
                        })
                        .collect()
                })
            })
            .collect();
        let each =
            fetching.into_iter().map(|one| one.join().unwrap_or_else(|_| vec![Err("panicked".to_owned())]));
        each.flat_map(|outcomes: Vec<Result<String, String>>| outcomes).collect()
    });
    let mut done = PutBack::default();
    for outcome in outcomes {
        match outcome {
            Ok(name) => {
                done.files += 1;
                done.names.insert(name);
            }
            Err(reason) => {
                done.failed += 1;
                done.reason.get_or_insert(reason);
            }
        }
    }
    Ok(done)
}

fn fetch(bucket: &dyn Shelf, key: &ObjectKey, place: &Place, path: &str, kept: Kept) -> Result<(), String> {
    let bytes = bucket.get(key)?.ok_or_else(|| format!("{key} is no longer in the bucket"))?;
    if u64::try_from(bytes.len()).ok() != Some(kept.size) {
        return Err(format!("{key} is not the size its manifest says"));
    }
    let put = Folder::open(&place.base).and_then(|base| base.write(path, &bytes, Some(kept.modified)));
    put.map_err(|e| e.to_string())
}

/// A manifest as the bucket keeps it: empty when there is none, or when what is there is not one.
fn read(bucket: &dyn Shelf, key: &ObjectKey) -> Result<Manifest, String> {
    Ok(bucket.get(key)?.and_then(|bytes| serde_json::from_slice(&bytes).ok()).unwrap_or_default())
}

fn manifest_key(area: BucketArea, project: &str, revision: &str) -> Result<ObjectKey, String> {
    ObjectKey::new(area, &format!("{project}/{revision}/manifest.json")).map_err(|e| e.to_string())
}

fn file_key(area: BucketArea, project: &str, revision: &str, name: &str) -> Result<ObjectKey, String> {
    ObjectKey::new(area, &format!("{project}/{revision}/{name}")).map_err(|e| e.to_string())
}
