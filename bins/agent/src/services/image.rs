//! A service's image on this server, fetched once by its digest with the image builder a Dockerfile app uses (decision
//! 0077), so behind the same wall. Its filesystem is whole when `image.json` beside it names the image it is of: that is
//! written last, and goes first when another image takes its place.

use std::collections::BTreeMap;
use std::path::Path;
use std::time::{Duration, Instant, SystemTime};

use serde::{Deserialize, Serialize};
use weft_contracts::AgentService;
use weft_domain::ImageConfig;
use weft_domain::build_cache::ImageCache;
use weft_domain::marketplace::Sha256Hex;
use weft_folders::Folder;
use weft_ports::{ImageBuild, ImageBuildError, ImageBuilder};

use super::folders::ServiceFolder;
use crate::disk::unless_gone;
use crate::disk_floor::FloorWatch;

/// How long one fetch, a few hundred megabytes, may take.
const LIMIT: Duration = Duration::from_secs(900);
/// How long after a fetch that failed began the next one may.
const BETWEEN: Duration = Duration::from_secs(60);
/// How often an image is tried while the agent runs.
const TRIES: u32 = 10;

const KEPT: &str = "image.json";
/// The next filesystem, until it is whole and takes the place of `rootfs`.
const NEXT: &str = "rootfs.next";

/// What `KEPT` holds.
#[derive(Debug, Serialize, Deserialize)]
struct Kept {
    image: String,
    runs: ImageConfig,
}

/// The fetches of an image that failed, one or more.
#[derive(Debug)]
struct Failed {
    times: u32,
    began: Instant,
    why: String,
}

/// One service's image, and which of those it was told to run could not be had since the agent started.
#[derive(Debug)]
pub(crate) struct ServiceImage {
    folder: ServiceFolder,
    failed: BTreeMap<String, Failed>,
}

/// When the filesystem that is there was whole; none where it was not fetched yet.
pub(super) fn fetched_at(folder: &ServiceFolder) -> std::io::Result<Option<SystemTime>> {
    unless_gone(std::fs::metadata(folder.path().join(KEPT)).and_then(|kept| kept.modified()))
}

impl ServiceImage {
    pub(crate) fn of(folder: ServiceFolder) -> Self {
        Self { folder, failed: BTreeMap::new() }
    }

    /// Has all that `service` needs on the disk before it starts, and says how its image runs: fetched now, unless it is
    /// there. Its container does not run meanwhile, as another image's filesystem takes the place of the one before.
    /// Or why not; asked again, it fetches again only when that is due.
    pub(crate) fn had(
        &mut self,
        service: &AgentService,
        images: Option<&dyn ImageBuilder>,
        floor: &FloorWatch,
        now: Instant,
    ) -> Result<ImageConfig, String> {
        let runs = match self.kept(&service.image) {
            Some(runs) => runs,
            None => self.fetched(service, images, floor, now)?,
        };
        self.folder.make()?;
        Ok(runs)
    }

    /// How `image` runs, when the filesystem that is there is the whole of it.
    pub(super) fn kept(&self, image: &str) -> Option<ImageConfig> {
        let json = std::fs::read(self.folder.path().join(KEPT)).ok()?;
        let kept: Kept = serde_json::from_slice(&json).ok()?;
        (kept.image == image).then_some(kept.runs)
    }

    /// Whether `image` may be fetched at `now`: not again too soon after a fetch that failed, or too often.
    pub(super) fn is_due(&self, image: &str, now: Instant) -> bool {
        self.failed.get(image).is_none_or(|failed| {
            failed.times < TRIES && now.saturating_duration_since(failed.began) >= BETWEEN
        })
    }

    fn fetched(
        &mut self,
        service: &AgentService,
        images: Option<&dyn ImageBuilder>,
        floor: &FloorWatch,
        now: Instant,
    ) -> Result<ImageConfig, String> {
        let image = &service.image;
        if let Some(failed) = self.failed.get(image)
            && !self.is_due(image, now)
        {
            return Err(failed.why.clone());
        }
        if let Some(full) = floor.refusal() {
            return Err(full);
        }
        // With nothing to fetch it with, that is a try that failed like any other.
        let fetched = images
            .ok_or_else(|| "a service's image is fetched with buildah, which this server lacks".to_owned())
            .and_then(|images| fetch(&self.folder, service, images));
        match &fetched {
            Ok(_) => {
                self.failed.remove(image);
            }
            Err(why) => {
                let times = self.failed.get(image).map_or(1, |before| before.times.saturating_add(1));
                self.failed.insert(image.clone(), Failed { times, began: now, why: why.clone() });
            }
        }
        fetched
    }
}

/// Fetches `service`'s image and puts its filesystem, with the files it was given, in the place of what is there. Until
/// that is whole, what is there stays.
fn fetch(
    folder: &ServiceFolder,
    service: &AgentService,
    images: &dyn ImageBuilder,
) -> Result<ImageConfig, String> {
    let image = &service.image;
    if !is_pinned(image) {
        return Err(format!("{image:?} names no image by its digest"));
    }
    let (context, next) = (folder.path().join("context"), folder.path().join(NEXT));
    let prepared = std::fs::create_dir_all(&context)
        .and_then(|()| std::fs::write(context.join("Dockerfile"), format!("FROM {image}\n")));
    prepared.map_err(|e| format!("cannot prepare to fetch {image}: {e}"))?;
    let named = weft_adapter_crypto::sha256_hex(image.as_bytes());
    let build = ImageBuild {
        context: &context,
        dockerfile: "Dockerfile",
        // The image's own, so that two services fetched at once never read each other's.
        tag: &format!("localhost/weft-service-{}", named.get(..16).unwrap_or(&named)),
        cache: ImageCache::Weft,
        args: &[],
        rootfs: &next,
        timeout: LIMIT,
        output: None,
    };
    let runs = images.build(&build).map_err(|error| match error {
        ImageBuildError::Failed(said) => format!("cannot fetch {image}: {said}"),
        other => format!("cannot fetch {image}: {other}"),
    })?;
    let kept = Kept { image: image.clone(), runs };
    let installed = put_files(&next, &service.files)
        .and_then(|()| install(folder, &next, &kept).map_err(|e| format!("cannot keep {image}: {e}")));
    if installed.is_err() {
        let _ = weft_folders::remove(&next);
    }
    installed.map(|()| kept.runs)
}

/// Whether `image` is `name@sha256:<digest>` and nothing else: it is written into a Dockerfile.
fn is_pinned(image: &str) -> bool {
    let plain = |c: char| c.is_ascii_alphanumeric() || matches!(c, '.' | '/' | ':' | '_' | '-');
    image.split_once("@sha256:").is_some_and(|(name, digest)| {
        name.starts_with(|c: char| c.is_ascii_alphanumeric())
            && name.chars().all(plain)
            && Sha256Hex::parse(digest).is_some()
    })
}

/// Writes each of `files` into the image's filesystem at `rootfs`, the folders above it made. A link the image has on
/// the way is refused, and one in the file's own place is replaced.
fn put_files(rootfs: &Path, files: &BTreeMap<String, String>) -> Result<(), String> {
    let written = |path: &str, contents: &str| {
        Folder::open(rootfs)?.write(path.trim_start_matches('/'), contents.as_bytes(), None)
    };
    for (path, contents) in files {
        written(path, contents)
            .map_err(|e| format!("cannot write {path} into the image's filesystem: {e}"))?;
    }
    Ok(())
}

/// Puts the whole filesystem at `next` in its place, and then says so. All of it is on the disk by then: it is never
/// fetched again, so a power cut must not leave empty files in it.
fn install(folder: &ServiceFolder, next: &Path, kept: &Kept) -> std::io::Result<()> {
    let (own, rootfs) = (Folder::open(folder.path())?, folder.rootfs());
    own.remove(KEPT)?;
    own.remove("rootfs")?;
    std::fs::rename(next, rootfs)?;
    own.remove("context")?;
    rustix::fs::syncfs(&own)?;
    own.write(KEPT, &serde_json::to_vec(kept)?, None)
}

#[cfg(test)]
#[path = "image_tests.rs"]
mod tests;
