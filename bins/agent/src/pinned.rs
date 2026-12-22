//! An image the agent builds once on its server from a pinned reference, with the image builder a Dockerfile app uses
//! (decision 0077), and keeps: Chrome's, for previews' screenshots (decision 0084), and the systems sites build on
//! (decision 0158). Its filesystem and how it runs are kept in a folder named for the reference, so another reference
//! is built afresh beside it, and nothing is built twice.

use std::path::{Path, PathBuf};
use std::time::Duration;

use weft_domain::ImageConfig;
use weft_domain::build_cache::ImageCache;
use weft_ports::{ImageBuild, ImageBuilder};

/// An image built from a reference and kept on the server.
pub(crate) struct Pinned<'a> {
    /// What it is, as what goes wrong names it: "Chrome's image".
    pub(crate) what: &'a str,
    /// The reference it is built from.
    pub(crate) image: &'a str,
    /// The folder its builds are kept in, one per reference.
    pub(crate) under: &'a Path,
    /// The name its layers are kept under.
    pub(crate) tag: &'a str,
    /// How long its first build, a pull, may take.
    pub(crate) limit: Duration,
}

impl Pinned<'_> {
    /// Its filesystem and how its image runs, and whether it was built now: the first time it is needed, with
    /// `images`, or kept from then. Why it could not be had.
    pub(crate) fn had(
        &self,
        images: Option<&dyn ImageBuilder>,
    ) -> Result<(PathBuf, ImageConfig, bool), String> {
        let digest = weft_adapter_crypto::sha256_hex(self.image.as_bytes());
        let dir = self.under.join(digest.get(..16).unwrap_or(&digest));
        let (rootfs, made) = (dir.join("rootfs"), dir.join("image.json"));
        if let Some(image) = std::fs::read(&made).ok().and_then(|json| serde_json::from_slice(&json).ok()) {
            return Ok((rootfs, image, false));
        }
        let what = self.what;
        let Some(images) = images else {
            return Err(format!("{what} is built with buildah, which this server lacks"));
        };
        let _ = std::fs::remove_dir_all(&dir);
        let prepared = std::fs::create_dir_all(dir.join("context"))
            .and_then(|()| std::fs::create_dir_all(&rootfs))
            .and_then(|()| std::fs::write(dir.join("context/Dockerfile"), format!("FROM {}\n", self.image)));
        prepared.map_err(|e| format!("cannot prepare {what}: {e}"))?;
        let build = ImageBuild {
            context: &dir.join("context"),
            dockerfile: "Dockerfile",
            tag: self.tag,
            cache: ImageCache::Weft,
            args: &[],
            rootfs: &rootfs,
            timeout: self.limit,
            output: Some(&dir.join("build.log")),
        };
        let image = images.build(&build).map_err(|e| format!("{what}: {e}"))?;
        let json = serde_json::to_vec(&image).map_err(|e| e.to_string())?;
        std::fs::write(&made, json).map_err(|e| format!("cannot keep {what}: {e}"))?;
        Ok((rootfs, image, true))
    }
}
