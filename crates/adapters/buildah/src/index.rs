//! What a store holds, read from buildah's own index files of it: buildah itself, asked, is a program started for each
//! image, and does not say which layers one is made of.

use std::collections::{BTreeMap, BTreeSet};
use std::io::ErrorKind;

use serde::Deserialize;
use serde::de::DeserializeOwned;

use super::store::Store;

/// What buildah says a store holds, in the store's own index files.
#[derive(Debug, Default)]
pub(crate) struct Index {
    pub(crate) layers: BTreeMap<String, Layer>,
    pub(crate) images: Vec<Image>,
}

#[derive(Debug, Deserialize)]
pub(crate) struct Layer {
    id: String,
    #[serde(default)]
    parent: Option<String>,
    /// What it takes of the disk, in bytes; less than nothing where buildah does not know.
    #[serde(default, rename = "diff-size")]
    size: i64,
}

#[derive(Debug, Deserialize)]
pub(crate) struct Image {
    pub(crate) id: String,
    #[serde(default)]
    pub(crate) names: Vec<String>,
    /// Its last layer, and the copies of it made for other users' namespaces.
    #[serde(default)]
    pub(crate) layer: Option<String>,
    #[serde(default, rename = "mapped-layers")]
    mapped: Vec<String>,
}

impl Index {
    /// None where it cannot be read, or not as Weft knows it.
    pub(crate) fn of(store: &Store) -> Option<Self> {
        let layers = entries::<Layer>(store, "layers")?;
        let images = entries(store, "images")?;
        Some(Self { layers: layers.into_iter().map(|layer| (layer.id.clone(), layer)).collect(), images })
    }

    /// `store`'s once it holds nothing but what is kept for the next build.
    pub(crate) fn settled(store: &Store) -> Option<Self> {
        if store.unpruned() { None } else { Self::of(store) }
    }

    /// The images with no name.
    pub(crate) fn nameless(&self) -> impl Iterator<Item = &String> {
        self.images.iter().filter(|image| image.names.is_empty()).map(|image| &image.id)
    }

    /// The layers it needs and does not hold itself.
    pub(crate) fn stands_on(&self) -> Vec<String> {
        let below = self
            .layers
            .values()
            .filter_map(|layer| layer.parent.as_ref())
            .chain(self.images.iter().flat_map(Image::last));
        below.filter(|layer| !self.layers.contains_key(*layer)).cloned().collect()
    }

    /// Each image's layers, by the image's id.
    pub(crate) fn images(&self) -> BTreeMap<String, BTreeSet<String>> {
        self.images.iter().map(|image| (image.id.clone(), self.made_of(image))).collect()
    }

    /// The layers of `image`, down to the first this store does not hold itself.
    pub(crate) fn made_of(&self, image: &Image) -> BTreeSet<String> {
        let mut all = BTreeSet::new();
        for last in image.last() {
            let mut next = Some(last);
            while let Some(layer) = next.filter(|layer| all.insert((*layer).clone())) {
                next = self.layers.get(layer).and_then(|layer| layer.parent.as_ref());
            }
        }
        all
    }

    /// What `layers` take of the disk, in bytes, but for those this store does not hold itself.
    pub(crate) fn size<'a>(&self, layers: impl IntoIterator<Item = &'a String>) -> u64 {
        let held = layers.into_iter().filter_map(|layer| self.layers.get(layer));
        held.filter_map(|layer| u64::try_from(layer.size).ok()).fold(0, u64::saturating_add)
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
