//! The images builds start from, once none has for a month (decision 0220). They are pulled into a store every
//! project's builds read (`bases`), each marked there with when a build last started from it.
//!
//! An image goes only when nothing stands on it. A project's store keeps the layers its builds made, and buildah reads
//! those below from the base image: with that gone, every later build in the store fails, whatever its Dockerfile
//! starts from by then. So a month is not enough by itself: a project that has left a base, and whose builds have failed
//! since, still holds the image made from it. What each store stands on is read from buildah's own index of it, and nothing
//! goes while one cannot be read or has not been pruned since its last build.
//!
//! A name a registry gives to a newer image leaves the one before with none. That one is given a name by its id: buildah
//! takes an image with no name for something the image above it left, to be removed with that one, from whichever store
//! that is. No build starts from it again, so it goes as soon as nothing stands on it.

use std::collections::{BTreeMap, BTreeSet};
use std::fs::File;
use std::io::ErrorKind;
use std::path::PathBuf;
use std::time::{Duration, SystemTime};

use serde::Deserialize;
use serde::de::DeserializeOwned;

use super::Buildah;
use super::prune::run;
use super::store::{Store, UNUSED_FOR};

/// How long one that could not go is left before it is looked at again.
const LOOKED_AT_AGAIN: Duration = Duration::from_secs(86_400);

/// What an image is called once its name is a newer one's, with the start of its id.
const LEFT: &str = "localhost/weft-left";

/// The file that says an image was pulled, and when a build last started from it.
#[derive(Debug)]
pub(crate) struct Mark(PathBuf);

impl Mark {
    /// `image`'s in the store `base`, whether or not it is there.
    pub(crate) fn of(base: &Store, image: &str) -> Self {
        Self(base.pulled().join(image.replace('/', "+")))
    }

    fn all(base: &Store) -> Vec<Self> {
        let entries = std::fs::read_dir(base.pulled()).into_iter().flatten().flatten();
        entries.map(|entry| Self(entry.path())).collect()
    }

    /// Says that a build starts from it now: whether it was pulled.
    pub(crate) fn used(&self) -> bool {
        self.date(Duration::ZERO)
    }

    /// Says that it was pulled just now. Without the mark the next build asks again, and buildah finds that it has it.
    pub(crate) fn pulled(&self) {
        let _ = std::fs::write(&self.0, "");
    }

    fn date(&self, ago: Duration) -> bool {
        let then = SystemTime::now().checked_sub(ago);
        then.is_some_and(|then| File::open(&self.0).and_then(|mark| mark.set_modified(then)).is_ok())
    }

    fn image(&self) -> String {
        self.0.file_name().unwrap_or_default().to_string_lossy().replace('+', "/")
    }

    fn unused_for(&self) -> Duration {
        let used = std::fs::metadata(&self.0).and_then(|mark| mark.modified()).ok();
        used.and_then(|used| used.elapsed().ok()).unwrap_or_default()
    }
}

impl Buildah {
    /// Names each image whose own name is a newer one's by now.
    pub(crate) fn name_left(&self) {
        let base = self.stores.base_images();
        let index = Index::of(&base).unwrap_or_default();
        if index.nameless().next().is_none() {
            return;
        }
        let Ok(_held) = base.building() else { return };
        for id in index.nameless() {
            let mut tag = self.command(&base);
            tag.args(["tag", id, &format!("{LEFT}:{}", id.get(..12).unwrap_or(id))]);
            if let Ok((false, why)) | Err(why) = run(tag) {
                eprintln!(
                    "buildah: the base image {id}, which has no name any more, was not given one: {why}"
                );
            }
        }
    }

    /// Removes what pulls stopped under way left, each image no build has started from for a month and each whose name
    /// is a newer one's, unless something stands on it. A build holds the store until it ends, so none is taken from
    /// under one.
    pub(crate) fn clear_base_images(&self) {
        let base = self.stores.base_images();
        let marks = Mark::all(&base);
        let due = marks.iter().any(|mark| mark.unused_for() >= UNUSED_FOR);
        if !(due || base.unpruned()) {
            return;
        }
        let Some(alone) = base.alone() else { return };
        base.left_in_tmp().iter().for_each(|left| self.remove(left));
        let mut going = if due { self.unused(&base, marks) } else { BTreeMap::new() };
        let index = Index::of(&base).unwrap_or_default();
        // One that lost its name since would go with an image made from it, whoever stands on it.
        if index.nameless().next().is_some() {
            return going.values().flatten().for_each(leave);
        }
        going.extend(index.left().map(|id| (id.clone(), Vec::new())));
        if going.is_empty() {
            return base.pruned(&alone);
        }
        let stores: Option<Vec<Index>> = self.stores.all().iter().map(Index::settled).collect();
        // Those not due by a mark are looked at again as soon as the stores can be told.
        let Some(stores) = stores else { return going.values().flatten().for_each(leave) };
        base.pruned(&alone);
        let stood_on: BTreeSet<String> = stores.iter().flat_map(Index::stands_on).collect();
        let mut held = index.images();
        for (id, marks) in going {
            let Some(layers) = held.remove(&id) else {
                marks.iter().for_each(leave);
                continue;
            };
            // A layer another image holds too stays with that one.
            let mut its_own =
                layers.iter().filter(|layer| !held.values().any(|other| other.contains(*layer)));
            if its_own.any(|layer| stood_on.contains(layer)) {
                marks.iter().for_each(leave);
            } else if self.remove_image(&base, &id, &marks) {
                continue;
            }
            held.insert(id, layers);
        }
    }

    /// The images in `base` no build has started from for a month, by any of their names, each with its marks.
    fn unused(&self, base: &Store, marks: Vec<Mark>) -> BTreeMap<String, Vec<Mark>> {
        let due = |mark: &&Mark| mark.unused_for() >= UNUSED_FOR;
        // Dockerfiles may give one image several names.
        let mut named: BTreeMap<String, Vec<Mark>> = BTreeMap::new();
        // Where it lists images, one it does not find is not there.
        if self.images(base, None).is_none() {
            marks.iter().filter(due).for_each(leave);
            return named;
        }
        for mark in marks {
            match self.images(base, Some(&mark.image())).and_then(|found| found.into_iter().next()) {
                Some(id) => named.entry(id).or_default().push(mark),
                None => drop(std::fs::remove_file(&mark.0)),
            }
        }
        // One that builds still call by another of its names stays, and the names they left are not due till tomorrow.
        named.retain(|_, marks| {
            let unused = marks.iter().all(|mark| due(&mark));
            if !unused {
                marks.iter().filter(due).for_each(leave);
            }
            unused
        });
        named
    }

    /// Removes the image `id`, its marks first: a mark alone would have builds believe that it is there. Whether it did.
    fn remove_image(&self, base: &Store, id: &str, marks: &[Mark]) -> bool {
        marks.iter().for_each(|mark| drop(std::fs::remove_file(&mark.0)));
        let names: Vec<String> = marks.iter().map(Mark::image).collect();
        let (names, why) = if names.is_empty() {
            (id.to_owned(), "whose name is a newer one's")
        } else {
            (names.join(", "), "which no build has started from for a month")
        };
        let mut rmi = self.command(base);
        rmi.args(["rmi", "--force", id]);
        match run(rmi) {
            Ok((true, _)) => {
                eprintln!("buildah: removed the base image {names}, {why}");
                true
            }
            Ok((false, why)) | Err(why) => {
                eprintln!("buildah: the base image {names} was not removed: {why}");
                marks.iter().for_each(|mark| {
                    mark.pulled();
                    leave(mark);
                });
                false
            }
        }
    }

    /// The ids of the images in `base`, or of the one a Dockerfile calls `named`; none where buildah cannot say.
    fn images(&self, base: &Store, named: Option<&str>) -> Option<Vec<String>> {
        let mut list = self.command(base);
        list.args(["images", "--quiet", "--no-trunc"]).args(named);
        let (ok, said) = run(list).ok()?;
        ok.then(|| {
            said.lines().filter_map(|line| line.trim().strip_prefix("sha256:")).map(str::to_owned).collect()
        })
    }
}

/// Leaves the image of `mark` for a day.
fn leave(mark: &Mark) {
    mark.date(UNUSED_FOR.saturating_sub(LOOKED_AT_AGAIN));
}

/// What buildah says a store holds, in the store's own index files.
#[derive(Debug, Default)]
struct Index {
    layers: BTreeMap<String, Option<String>>,
    images: Vec<Image>,
}

#[derive(Debug, Deserialize)]
struct Layer {
    id: String,
    #[serde(default)]
    parent: Option<String>,
}

#[derive(Debug, Deserialize)]
struct Image {
    id: String,
    #[serde(default)]
    names: Vec<String>,
    /// Its last layer, and the copies of it made for other users' namespaces.
    #[serde(default)]
    layer: Option<String>,
    #[serde(default, rename = "mapped-layers")]
    mapped: Vec<String>,
}

impl Index {
    /// None where it cannot be read, or not as Weft knows it.
    fn of(store: &Store) -> Option<Self> {
        let layers = entries::<Layer>(store, "layers")?;
        let images = entries(store, "images")?;
        Some(Self { layers: layers.into_iter().map(|layer| (layer.id, layer.parent)).collect(), images })
    }

    /// `store`'s once it holds nothing but what is kept for the next build.
    fn settled(store: &Store) -> Option<Self> {
        if store.unpruned() { None } else { Self::of(store) }
    }

    /// The images with no name.
    fn nameless(&self) -> impl Iterator<Item = &String> {
        self.images.iter().filter(|image| image.names.is_empty()).map(|image| &image.id)
    }

    /// The images whose name is a newer one's (`LEFT`).
    fn left(&self) -> impl Iterator<Item = &String> {
        let left = |image: &&Image| image.names.iter().all(|name| name.starts_with(LEFT));
        self.images.iter().filter(left).map(|image| &image.id)
    }

    /// The layers it needs and does not hold itself.
    fn stands_on(&self) -> Vec<String> {
        let below = self.layers.values().flatten().chain(self.images.iter().flat_map(Image::last));
        below.filter(|layer| !self.layers.contains_key(*layer)).cloned().collect()
    }

    /// Each image's layers, by the image's id.
    fn images(&self) -> BTreeMap<String, BTreeSet<String>> {
        let layers = |image: &Image| {
            let mut all = BTreeSet::new();
            for last in image.last() {
                let mut next = Some(last);
                while let Some(layer) = next.filter(|layer| all.insert((*layer).clone())) {
                    next = self.layers.get(layer).and_then(Option::as_ref);
                }
            }
            all
        };
        self.images.iter().map(|image| (image.id.clone(), layers(image))).collect()
    }
}

impl Image {
    fn last(&self) -> impl Iterator<Item = &String> {
        self.layer.iter().chain(&self.mapped)
    }
}

/// What `store`'s index of its `what` lists, whichever driver keeps it (`overlay-layers/layers.json`).
fn entries<T: DeserializeOwned>(store: &Store, what: &str) -> Option<Vec<T>> {
    let mut all = Vec::new();
    for folder in std::fs::read_dir(store.root()).ok()? {
        let folder = folder.ok()?;
        if !folder.file_name().to_string_lossy().ends_with(&format!("-{what}")) {
            continue;
        }
        match std::fs::read(folder.path().join(format!("{what}.json"))) {
            Ok(text) => all.extend(serde_json::from_slice::<Vec<T>>(&text).ok()?),
            Err(error) if error.kind() == ErrorKind::NotFound => {}
            Err(_) => return None,
        }
    }
    Some(all)
}

#[cfg(test)]
#[path = "base_images_tests.rs"]
mod tests;
