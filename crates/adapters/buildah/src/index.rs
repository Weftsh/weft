//! What a store holds, read from buildah's own index files of it: which layers an image is made of, buildah does not
//! tell.

use std::collections::BTreeMap;
use std::io::ErrorKind;

use serde::Deserialize;
use serde::de::DeserializeOwned;

use super::store::Store;

/// What buildah says a store holds, in the store's own index files.
#[derive(Debug, Default)]
pub(crate) struct Index {
    pub(crate) layers: BTreeMap<String, Layer>,
    images: Vec<Image>,
}

#[derive(Debug, Deserialize)]
pub(crate) struct Layer {
    id: String,
    #[serde(default)]
    parent: Option<String>,
}

#[derive(Debug, Deserialize)]
struct Image {
    /// Its last layer, and the copies of it made for other users' namespaces.
    #[serde(default)]
    layer: Option<String>,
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

    /// The layers it needs and does not hold itself.
    pub(crate) fn stands_on(&self) -> Vec<String> {
        let below = self
            .layers
            .values()
            .filter_map(|layer| layer.parent.as_ref())
            .chain(self.images.iter().flat_map(Image::last));
        below.filter(|layer| !self.layers.contains_key(*layer)).cloned().collect()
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
