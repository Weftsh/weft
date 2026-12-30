//! What an agent is given beyond its control plane, its source and its runtimes: as it runs on a server
//! (`standard`), or as a test equips it, with stand-ins for what is outside.

use std::sync::Arc;
use std::thread::JoinHandle;

use weft_adapter_git::GitSource;
use weft_contracts::LINES_SOCKET;
use weft_contracts::weft_lines::LinesOf;
use weft_ports::{CommandRunner, ImageBuilder, Runtime, Source};

use crate::apps::left::Left;
use crate::lasting::lasting;
use crate::{Agent, Config, LinesLeaving, router_lines, runtimes, shelf};

impl Agent {
    /// An agent that takes over from the one before it; an error, with nothing changed, while what that one left cannot
    /// be read (decision 2406).
    pub fn new(
        config: Config,
        source: Box<dyn Source + Send + Sync>,
        runner: Box<dyn CommandRunner + Send + Sync>,
        runtime: Box<dyn Runtime + Send + Sync>,
    ) -> std::io::Result<Self> {
        Ok(Self::taking_over(Left::read(config.data_dir.clone())?, config, source, runner, runtime))
    }

    /// The same agent, building Dockerfiles with `images` (buildah on a server, a fake in tests).
    #[must_use]
    pub fn with_images(mut self, images: impl ImageBuilder + 'static) -> Self {
        self.images = Some(Arc::new(images));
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
            Arc::new(move |bucket| open(bucket).map(|store| Arc::new(store) as Arc<dyn shelf::Shelf>));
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

    /// The same agent, reading how full its disk is with `gauge` (decision 0185): `statvfs` on a server; a test says
    /// what is free, or `None` to keep the floor out of it.
    #[must_use]
    pub fn with_disk(
        mut self,
        gauge: impl Fn(&std::path::Path) -> Option<weft_domain::FreeDisk> + Send + Sync + 'static,
    ) -> Self {
        self.floor = Arc::new(crate::disk_floor::FloorWatch::new(
            self.config.data_dir.clone(),
            self.config.disk_floor,
            Arc::new(gauge),
        ));
        self
    }

    /// The agent as it runs on a server: code from git, apps in containers where runc can make them (decision
    /// 0047), each build command in a container of its own beside them (decision 0062), Dockerfiles built with
    /// buildah where it is installed (decision 0077), as are the systems Jekyll and Middleman sites build on (decision
    /// 0158), and the runtime each repository asks for fetched from nodejs.org
    /// and the npm registry, and Hugo or Zola from GitHub's releases, unless `WEFT_NODE_DIST` is set empty (decisions
    /// 0090, 0157).
    pub fn standard(config: Config) -> std::io::Result<Self> {
        // Before anything is written, started or stopped: while it cannot be read, this agent does not start, and
        // systemd tries again (decision 2406).
        let left = Left::read(config.data_dir.clone())?;
        // Before Host::probe / buildah: raise soft NOFILE so an upgraded agent (unit still without LimitNOFILE)
        // can pass `--ulimit` and inherit a ceiling above 1,024 (decision 0204). As root, also write the
        // LimitNOFILE drop-in so already-provisioned units pick up the hard limit on the next start.
        crate::nofile_limit::raise_for_this_process();
        crate::nofile_limit::reconcile_systemd_units();
        // Before anything that takes time: the agent before this one may have sent the router apps that went with it
        // (decision 0034), and until this one can ask its runtime what runs, the router holds their requests.
        if let Err(error) = crate::apps::leave_out_the_unanswered(&config.data_dir) {
            tracing::error!(%error, "could not tell the router what answers");
        }
        let source = Box::new(GitSource::new(config.git_base.clone()));
        let (runtime, runner, contained) = runtimes::chosen(&config)?;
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
        let mut agent = Self::taking_over(left, config, source, runner, runtime);
        // Before the slower checks below: the agent before this one may have remembered apps that went with it,
        // whose requests the router would send where nothing listens (decision 0034).
        if let Err(reason) = agent.apps.publish_what_runs() {
            tracing::error!(%reason, "could not tell the router what runs");
        }
        agent.images = runtimes::images(&agent.config.data_dir).map(Arc::from);
        let buildah = agent.images.is_some();
        let config = &mut agent.config;
        config.screenshot_image = runtimes::screenshots(config.screenshot_image.take(), contained, buildah);
        config.ruby_image = runtimes::systems(config.ruby_image.take(), contained, buildah);
        Ok(match toolchains {
            Some(toolchains) => agent.with_toolchains(toolchains),
            None => agent,
        })
    }

    /// Sends the control plane what `lines` keeps, and what the router beside it says, while its answers ask for them,
    /// each on a thread of its own. Without that thread, or once it ends, none are kept, and jobs and apps go on.
    pub fn sends_lines(&self, lines: &LinesLeaving) {
        let started = self.sending("weft-lines", lines, LinesOf::Agent);
        match started {
            Ok(_) => drop(self.lines.set(lines.clone())),
            Err(error) => tracing::warn!(%error, "this agent cannot send the control plane its own lines"),
        }
        let (routers, path) = (LinesLeaving::default(), self.config.data_dir.join(LINES_SOCKET));
        let (taking, ended) = (routers.clone(), routers.clone());
        let started = self.sending("weft-router-lines", &routers, LinesOf::Router).and_then(|_| {
            let take = move || router_lines::take_in(&taking, &path);
            lasting("weft-lines-in", take, move || ended.no_longer_sent(LinesOf::Router))
        });
        match started {
            Ok(_) => drop(self.router_lines.set(routers)),
            Err(error) => {
                tracing::warn!(%error, "this agent cannot send the control plane the router's lines");
            }
        }
    }

    fn sending(&self, thread: &str, lines: &LinesLeaving, of: LinesOf) -> std::io::Result<JoinHandle<()>> {
        let (sending, ended, client) = (lines.clone(), lines.clone(), self.client.clone());
        lasting(thread, move || sending.send_on(&client, of), move || ended.no_longer_sent(of))
    }

    /// Takes what the answer to a claim says of this agent's own lines and the router's: absent, none are sent.
    pub(crate) fn told_of_lines(&self, from: Option<weft_contracts::LinesFrom>) {
        for lines in [&self.lines, &self.router_lines].into_iter().filter_map(|lines| lines.get()) {
            lines.told_by_a_claim(from);
        }
    }
}
