use std::path::Path;
use std::time::Duration;

use weft_domain::ImageConfig;
use weft_domain::build_cache::ImageCache;

/// An image to build from a Dockerfile (decision 0077), and where its filesystem goes.
#[derive(Debug, Clone, Copy)]
pub struct ImageBuild<'a> {
    /// The build's context: the project's directory in the checkout.
    pub context: &'a Path,
    /// The Dockerfile, relative to `context`.
    pub dockerfile: &'a str,
    /// The image's name in the builder's own store, the same for every build of a project, so the next build
    /// reuses the layers this one made.
    pub tag: &'a str,
    /// Whose layers and cache mounts it starts from and leaves for the next one: a build reads and changes nothing
    /// that one with another left, by any name or path.
    pub cache: ImageCache<'a>,
    /// Build arguments: the project's build variables. As with Docker, only the `ARG`s the Dockerfile declares
    /// see them.
    pub args: &'a [(String, String)],
    /// Where the image's filesystem goes, in place of whatever is there, each file owned by the user the image gives
    /// it where the builder runs as root, and every file by the builder's own user where it does not. In a checkout
    /// (`ImageConfig::ROOTFS`), what the repository left at that path is its word: a link there is replaced, never
    /// followed.
    pub rootfs: &'a Path,
    pub timeout: Duration,
    /// The build's log, added to as the builder prints, after a line naming what it builds.
    pub output: Option<&'a Path>,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ImageBuildError {
    /// The Dockerfile did not build: the end of what the builder printed says why.
    #[error("the image did not build: {0}")]
    Failed(String),
    /// Stopped after `seconds`, with the end of what the builder had `said` by then, if anything.
    #[error("{}", took_longer(*seconds, said))]
    TimedOut { seconds: u64, said: String },
    /// The builder could not be run at all (it is not installed, or this server cannot run it).
    #[error("could not build the image: {0}")]
    Unavailable(String),
}

/// That a build was stopped is the first line and the last: a pull request's comment shows only the first of a failure,
/// and a list of failures only the last.
fn took_longer(seconds: u64, said: &str) -> String {
    let stopped = format!("the image took longer than {seconds} seconds to build, and was stopped");
    if said.is_empty() { stopped } else { format!("{stopped}\n{said}\n{stopped}") }
}

/// Builds images from Dockerfiles on the server, with no daemon.
pub trait ImageBuilder: Send + Sync {
    /// Builds the image, fills `rootfs` with its filesystem, and says how it runs.
    fn build(&self, build: &ImageBuild<'_>) -> Result<ImageConfig, ImageBuildError>;

    /// Removes what earlier builds left unused in the builder's own store, keeping every image that has a name (each
    /// project's, so its next build starts from its layers, and the base images those builds start from) and
    /// anything a build under way uses. Does nothing where the builder keeps no store of its own.
    fn prune_unused(&self) {}

    /// Gives up the images it keeps only for a build to come (one builds started from, which nothing it holds is made
    /// from any more), the one used longest ago first, until `enough` says that there is room, and nothing a build
    /// under way uses. A build that needs one fetches it again. Whether it gave up anything: never where the builder
    /// keeps no store of its own.
    fn make_room(&self, _enough: &dyn Fn() -> bool) -> bool {
        false
    }
}
