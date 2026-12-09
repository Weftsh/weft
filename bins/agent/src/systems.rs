//! The systems sites build on in place of the server's (decision 0158): Ruby's, for Jekyll and Middleman, from Ruby's
//! official image, pinned by its digest unless `WEFT_RUBY_IMAGE` names another, built once on this server with buildah
//! as Chrome's is, and kept for every build after.

use std::path::Path;
use std::time::Duration;

use weft_application::build_system::PreparedSystem;
use weft_domain::BuildSystem;
use weft_ports::ImageBuilder;

use crate::Agent;
use crate::pinned::Pinned;

/// How long a system's first build, a pull of a few hundred megabytes, may take.
const LIMIT: Duration = Duration::from_secs(900);

impl Agent {
    /// What prepares the systems builds here run on, where this server can: builds run in containers, and the images
    /// they come from are built with buildah (`ruby_image` is set only then, as the agent starts).
    pub(crate) fn systems(&self) -> Option<impl Fn(BuildSystem) -> Result<PreparedSystem, String> + '_> {
        let ruby = self.config.ruby_image.as_deref()?;
        let images = self.images.as_deref()?;
        let under = self.config.data_dir.join("systems");
        Some(move |system: BuildSystem| match system {
            BuildSystem::Ruby => prepared(&under, system, ruby, images),
        })
    }
}

/// `system`, from `image`, kept in `under`: the log names the image without its digest.
fn prepared(
    under: &Path,
    system: BuildSystem,
    image: &str,
    images: &dyn ImageBuilder,
) -> Result<PreparedSystem, String> {
    let name = system.name().to_ascii_lowercase();
    let pinned = Pinned {
        what: &format!("{}'s image", system.name()),
        image,
        under: &under.join(&name),
        tag: &format!("localhost/weft-system-{name}"),
        limit: LIMIT,
    };
    let (root, config, pulled) = pinned.had(Some(images))?;
    let from = image.split_once("@sha256:").map_or(image, |(named, _)| named).to_owned();
    Ok(PreparedSystem { root, image: config, from, pulled })
}

#[cfg(test)]
#[path = "systems_tests.rs"]
mod tests;
