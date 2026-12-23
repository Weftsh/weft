//! A build from a Dockerfile (decision 0077): the image built on the server, its filesystem put in the revision's
//! checkout, and how it runs kept in the deploy spec, with one web process by default, or one worker when the
//! project is worker-only (decision 0206).
//!
//! The builder must not put that filesystem inside the Docker/Buildah context while the image builds: a Dockerfile
//! that `COPY . .` (and a whole-tree check after it) would otherwise see Weft's own `.weft-image` folder.

use std::path::Path;

use weft_domain::build_cache::{CacheKind, ImageCache};
use weft_domain::{DeploySpec, ImageConfig, Service, ServiceKind};
use weft_ports::{ImageBuild, ImageBuilder};

use crate::server_build::{BuildOutcome, BuildRequest};

/// Builds the image `spec`'s Dockerfile describes, in `dir` (the project's directory), with `args` as its build
/// arguments: the project's build variables, as every build's commands get them.
pub(crate) fn build_image(
    request: &BuildRequest<'_>,
    builder: Option<&dyn ImageBuilder>,
    mut spec: DeploySpec,
    dir: &Path,
    args: &[(String, String)],
) -> BuildOutcome {
    let Some(builder) = builder else {
        let why = "this server cannot build a Dockerfile: it needs buildah, which Weft's install puts in";
        return BuildOutcome::failed(why.to_owned(), Some(spec));
    };
    let dockerfile = spec.build.dockerfile.clone().unwrap_or_default();
    // The place the app runs from in the end. The builder writes outside the checkout and moves it here once built,
    // in place of whatever the repository has there, so no checkout leaks `.weft-image` into `COPY . .`, and none
    // that commits it as a link has the image written where that leads.
    let rootfs = request.workdir.join(ImageConfig::ROOTFS);
    let build = ImageBuild {
        context: dir,
        dockerfile: &dockerfile,
        tag: request.image,
        cache: ImageCache::Project(request.deployment.project, CacheKind::of(request.production)),
        args,
        rootfs: &rootfs,
        timeout: request.timeout,
        output: request.log,
    };
    let config = match builder.build(&build) {
        Ok(config) => config,
        Err(error) => return BuildOutcome::failed(error.to_string(), Some(spec)),
    };
    if config.args().is_empty() {
        let why =
            format!("the image built from {dockerfile} names nothing to run: give it a CMD or an ENTRYPOINT");
        return BuildOutcome::failed(why, Some(spec));
    }
    let (name, kind) =
        if request.worker_only { ("worker", ServiceKind::Worker) } else { ("web", ServiceKind::Web) };
    spec.services = vec![Service { name: name.to_owned(), command: config.command(), kind }];
    spec.image = Some(config);
    BuildOutcome::built(spec)
}
