//! What one revision's caches send to the team's bucket, and take back from it (decision 0106). Each area keeps a
//! revision's files under `<area>/<project>/<revision>/<place>/<path>`, listed with their sizes and when they changed
//! in `<area>/<project>/<revision>/manifest.json`. A manifest is read again just before it is written and only what
//! changed here is applied to it, so two servers that briefly run the same revision (an app moving) lose nothing of
//! each other's. The manifest is sealed (decision 0227) and holds each file's digest, so a file is put back only as
//! a server that runs the app sent it; and of what is in Next.js's own server folders, beside the build's code, only
//! what it renders is sent or put back.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use weft_adapter_crypto::sha256_hex;
use weft_domain::kept::{CacheArea, KeptObject};
use weft_domain::{ObjectKey, ProjectId, RevisionId};
use weft_folders::Folder;

use crate::caches_files;
use crate::sealed::{Taken, TeamBucket};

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
    pub(crate) area: CacheArea,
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

    /// Whether the file at `path` in it is one the bucket keeps. Next.js renders its pages into the folders its build
    /// left their code in (`page.js`, its manifests): only what it renders is a cache, and code is never one.
    pub(crate) fn caches(&self, path: &str) -> bool {
        let ends = |some: &[&str]| some.iter().any(|end| path.ends_with(end));
        match self.name {
            "app" => ends(&[".html", ".rsc", ".meta", ".body"]),
            "pages" => ends(&[".html", ".json"]) && !ends(&["manifest.json", ".nft.json"]),
            _ => true,
        }
    }
}

/// What a manifest says of one file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Kept {
    pub(crate) size: u64,
    /// Its bytes' SHA-256, in hexadecimal.
    pub(crate) sha256: String,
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
    kept: BTreeMap<CacheArea, Manifest>,
    changed: BTreeMap<CacheArea, BTreeMap<String, Option<Kept>>>,
    had: BTreeSet<String>,
}

impl Known {
    fn has(&self, area: CacheArea, name: &str) -> Option<&Kept> {
        self.kept.get(&area).and_then(|manifest| manifest.files.get(name))
    }

    fn change(&mut self, area: CacheArea, name: String, to: Option<Kept>) {
        let files = &mut self.kept.entry(area).or_default().files;
        match to {
            Some(ref kept) => files.insert(name.clone(), kept.clone()),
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
    bucket: &TeamBucket,
    (project, revision): (&str, &str),
    places: &[Place],
    known: &mut Known,
) -> Result<Sent, String> {
    if !known.read {
        for area in CacheArea::ALL {
            known.kept.insert(area, read(bucket, &list_of(area, project, revision)?)?.unwrap_or_default());
        }
        known.read = true;
    }
    let mut sent = Sent::default();
    let (mut files, mut bytes) = known.totals();
    for place in places {
        let Ok(folder) = place.folder() else { continue };
        let (found, whole) = caches_files::walk(&folder, MOST_ENTRIES);
        let mut seen = BTreeSet::new();
        for file in found.into_iter().filter(|file| place.caches(&file.path)) {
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
            let (more, was) = (usize::from(before.is_none()), before.map_or(0, |kept| kept.size));
            if files + more > MOST_FILES || bytes.saturating_sub(was).saturating_add(file.size) > MOST_BYTES {
                sent.over = true;
                continue;
            }
            let Ok(contents) = folder.read(&file.path, LARGEST) else { continue };
            let size = u64::try_from(contents.len()).unwrap_or(u64::MAX);
            let sha256 = sha256_hex(&contents);
            bucket.put_listed(&key, contents)?;
            (files, bytes) = (files + more, bytes.saturating_sub(was).saturating_add(size));
            known.change(place.area, name, Some(Kept { size, sha256, modified: file.modified }));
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

/// Writes each manifest this server changed: as the bucket has it now, with this server's changes on top. One the
/// control plane did not seal holds nothing to add to.
fn say(bucket: &TeamBucket, (project, revision): (&str, &str), known: &mut Known) -> Result<(), String> {
    for area in CacheArea::ALL {
        let Some(changed) = known.changed.get(&area).filter(|changed| !changed.is_empty()) else { continue };
        let list = list_of(area, project, revision)?;
        let mut manifest = read(bucket, &list)?.unwrap_or_default();
        for (name, to) in changed {
            match to {
                Some(kept) => manifest.files.insert(name.clone(), kept.clone()),
                None => manifest.files.remove(name),
            };
        }
        let written = serde_json::to_vec(&manifest).map_err(|e| e.to_string())?;
        bucket.keep_bytes(&list, written).map_err(|e| e.to_string())?;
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
    /// Why what a list there names was left where it is: the control plane did not seal it.
    pub(crate) unsealed: Option<&'static str>,
}

/// Puts back into `places` what the bucket keeps of the revision's caches, each file as it was when it was sent
/// (its digest checked, and when it last changed kept), a few at a time. What its manifest names outside `places`, or
/// beyond what the bucket keeps of a revision, is left.
pub(crate) fn put_back(
    bucket: &TeamBucket,
    (project, revision): (&str, &str),
    places: &[Place],
) -> Result<PutBack, String> {
    let (mut wanted, mut done) = (Vec::new(), PutBack::default());
    let (mut files, mut bytes) = (0, 0_u64);
    for area in CacheArea::ALL {
        let manifest = match read(bucket, &list_of(area, project, revision)?)? {
            Ok(manifest) => manifest,
            Err(why) => {
                done.unsealed = Some(why);
                continue;
            }
        };
        for (name, kept) in manifest.files {
            let Some((place, path)) = name.split_once('/') else { continue };
            let place = places.iter().find(|p| p.area == area && p.name == place && p.caches(path));
            let Some(place) = place else { continue };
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
                            fetch(bucket, key, place, path, kept).map(|()| name.clone())
                        })
                        .collect()
                })
            })
            .collect();
        let each =
            fetching.into_iter().map(|one| one.join().unwrap_or_else(|_| vec![Err("panicked".to_owned())]));
        each.flat_map(|outcomes: Vec<Result<String, String>>| outcomes).collect()
    });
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

fn fetch(bucket: &TeamBucket, key: &ObjectKey, place: &Place, path: &str, kept: &Kept) -> Result<(), String> {
    let bytes = bucket.take_listed(key, kept.size, &kept.sha256)?;
    let put = Folder::open(&place.base).and_then(|base| base.write(path, &bytes, Some(kept.modified)));
    put.map_err(|e| e.to_string())
}

/// A manifest as the bucket keeps it: empty when there is none, or when what was sealed is not one. `Err` within where
/// the control plane did not seal what is there, which counts for nothing.
fn read(bucket: &TeamBucket, list: &KeptObject) -> Result<Result<Manifest, &'static str>, String> {
    Ok(match bucket.take_bytes(list)? {
        Taken::Nothing => Ok(Manifest::default()),
        Taken::Sealed(bytes) => Ok(serde_json::from_slice(&bytes).unwrap_or_default()),
        Taken::Unsealed(why) => Err(why),
    })
}

/// The list of a revision's cached files in `area`.
fn list_of(area: CacheArea, project: &str, revision: &str) -> Result<KeptObject, String> {
    let project = ProjectId::parse(project).map_err(|e| e.to_string())?;
    let revision = RevisionId::parse(revision).map_err(|e| e.to_string())?;
    Ok(KeptObject::AppCaches { area, project, revision })
}

fn file_key(area: CacheArea, project: &str, revision: &str, name: &str) -> Result<ObjectKey, String> {
    ObjectKey::new(area.bucket(), &format!("{project}/{revision}/{name}")).map_err(|e| e.to_string())
}
