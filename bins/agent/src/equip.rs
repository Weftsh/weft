//! What an agent is given beyond its control plane, its source and its runtimes: as it runs on a server
//! (`standard`), or as a test equips it, with stand-ins for what is outside.

use std::sync::Arc;

use weft_adapter_git::GitSource;
use weft_ports::ImageBuilder;

use crate::{Agent, Config, runtimes, shelf};

impl Agent {
    /// The same agent, building Dockerfiles with `images` (buildah on a server, a fake in tests).
    #[must_use]
    pub fn with_images(mut self, images: impl ImageBuilder + 'static) -> Self {
        self.images = Some(Box::new(images));
        self
    }

    /// The same agent, building and running apps on the runtime each repository asks for, as `toolchains` provides it
    /// (decision 0090): from nodejs.org and the npm registry on a server, a mirror in a folder in tests.
    #[must_use]
    pub fn with_toolchains(mut self, toolchains: impl weft_ports::Toolchains + 'static) -> Self {
        if let Some(apps) = Arc::get_mut(&mut self.apps) {
            apps.set_toolchains(Arc::new(toolchains));
        }
        self
    }

    /// The same agent, opening the team's bucket with `open` instead of over S3 (tests keep it in memory).
    #[must_use]
    pub fn with_buckets<T: weft_ports::ObjectStore + 'static>(
        mut self,
        open: impl Fn(&weft_contracts::AgentBucket) -> Result<T, String> + Send + Sync + 'static,
    ) -> Self {
        self.buckets =
            Box::new(move |bucket| open(bucket).map(|store| Arc::new(store) as Arc<dyn shelf::Shelf>));
        self
    }

    /// The same agent, telling time by `clock` (tests move time instead of waiting).
    #[must_use]
    pub fn with_clock(mut self, clock: impl weft_ports::Clock + 'static) -> Self {
        if let Some(apps) = Arc::get_mut(&mut self.apps) {
            apps.set_clock(Box::new(clock));
        }
        self
    }

    /// The agent as it runs on a server: code from git, apps in containers where runc can make them (decision
    /// 0047), each build command in a container of its own beside them (decision 0062), Dockerfiles built with
    /// buildah where it is installed (decision 0077), as are the systems Jekyll and Middleman sites build on (decision
    /// 0158), and the runtime each repository asks for fetched from nodejs.org
    /// and the npm registry, and Hugo or Zola from GitHub's releases, unless `WEFT_NODE_DIST` is set empty (decisions
    /// 0090, 0157).
    pub fn standard(mut config: Config) -> std::io::Result<Self> {
        let source = Box::new(GitSource::new(config.git_base.clone()));
        let (runtime, runner, contained) = runtimes::chosen(&config)?;
        let images = runtimes::images();
        config.screenshot_image = runtimes::screenshots(config.screenshot_image, contained, images.is_some());
        config.ruby_image = runtimes::systems(config.ruby_image, contained, images.is_some());
        let toolchains = config
            .node_dist
            .as_deref()
            .map(|dist| {
                let root = config.data_dir.join("toolchains");
                let roots = config.cert_file.as_deref();
                weft_adapter_toolchains::ServerToolchains::new(root, Some(dist), &config.npm_registry, roots)
                    .map(|toolchains| toolchains.with_github(&config.github_releases, &config.github_api))
            })
            .transpose()
            .map_err(std::io::Error::other)?;
        let mut agent = Self::new(config, source, runner, runtime);
        agent.images = images;
        Ok(match toolchains {
            Some(toolchains) => agent.with_toolchains(toolchains),
            None => agent,
        })
    }
}
