//! Each service this server is told to run, on a thread of its own, so that none holds up an app, a job or another
//! service: its image is fetched, it is started on its port, and looked at until it listens. A step is one of the
//! agent's in `specs/tla/ServiceRuns.tla`, judged on what was told last and on what the runtime says runs now, never on
//! what an earlier step or an earlier agent did: so one that runs already is taken over.

use std::collections::BTreeSet;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};
use std::time::Instant;

use weft_contracts::{AgentService, StartStep};
use weft_domain::{AppLimits, ImageConfig};
use weft_ports::{ImageBuilder, ProcessSpec, ProcessStatus, ServiceProcess};

use super::folders::ServiceFolder;
use super::image::ServiceImage;
use super::saying::{Stands, fit};
use super::{Again, Services, health};
use crate::Agent;
use crate::apps::Apps;
use crate::disk_floor::FloorWatch;
use crate::held::EVERY;
use crate::lasting::lasting;

/// Where a service finds the folder for its dumps in its container.
const DUMPS: &str = "/var/lib/weft-dumps";

/// The services that have a thread, by id.
#[derive(Debug, Default)]
pub(crate) struct Threads(Mutex<BTreeSet<String>>);

impl Threads {
    fn held(&self) -> MutexGuard<'_, BTreeSet<String>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Agent {
    /// Gives each service it was told to run a thread, unless it has one. Each lasts until its service is no longer
    /// named, or `on` is dropped; one that panicked is made again at the next look.
    pub(crate) fn run_services(&self, on: &Arc<()>) {
        let told = self.services.told.last();
        for AgentService { id, .. } in told.iter().flat_map(|told| &told.services) {
            if !self.services.threads.held().insert(id.clone()) {
                continue;
            }
            let running = match Running::of(self, id) {
                Ok(running) => running,
                Err(reason) => {
                    // It keeps its place among the threads, so this is said once.
                    tracing::error!(service = id, %reason, "a service is not run: its id is none");
                    continue;
                }
            };
            let (on, services, of) = (Arc::downgrade(on), Arc::clone(&self.services), id.clone());
            let ended = move || {
                services.threads.held().remove(&of);
            };
            match lasting("service", move || running.until_gone(&on), ended) {
                Ok(thread) => self.beside.hold([thread]),
                Err(reason) => {
                    self.services.threads.held().remove(id);
                    tracing::error!(service = id, %reason, "a service has no thread to run it yet");
                }
            }
        }
    }
}

/// One service, as its thread knows it.
struct Running {
    id: String,
    apps: Arc<Apps>,
    services: Arc<Services>,
    images: Option<Arc<dyn ImageBuilder>>,
    floor: Arc<FloorWatch>,
    folder: ServiceFolder,
    image: ServiceImage,
    /// What holds its start up, until that is over.
    why: Option<String>,
    /// When a start that failed is tried again.
    again: Again,
    /// Whether it was found to listen since it last started, or since this agent did.
    listens: bool,
}

impl Running {
    fn of(agent: &Agent, id: &str) -> Result<Self, String> {
        let folder = ServiceFolder::of(&agent.config.data_dir, id).map_err(|e| e.to_string())?;
        Ok(Self {
            id: id.to_owned(),
            apps: Arc::clone(&agent.apps),
            services: Arc::clone(&agent.services),
            images: agent.images.clone(),
            floor: Arc::clone(&agent.floor),
            image: ServiceImage::of(folder.clone()),
            folder,
            why: None,
            again: Again::default(),
            listens: false,
        })
    }

    /// A step every second, each on what was told last.
    fn until_gone(mut self, on: &Weak<()>) {
        while on.strong_count() > 0 && self.step(Instant::now) {
            std::thread::sleep(EVERY);
        }
    }

    /// Does the one thing that is next for the service. False when the server is not told to run it.
    fn step(&mut self, clock: impl Fn() -> Instant) -> bool {
        let told = self.services.told.last();
        let service = told.iter().flat_map(|told| &told.services).find(|service| service.id == self.id);
        let Some(service) = service else { return false };
        // While the runtime cannot say what runs, it may run.
        let Ok(listed) = self.apps.runtime().processes() else { return true };
        let is = listed.into_iter().find_map(|(id, is)| (id == self.id).then_some(is));
        if is == Some(ProcessStatus::Running) {
            self.look(service);
            return true;
        }
        self.listens = false;
        if let Err(why) = self.apps.service_ports().ended(&self.id) {
            self.held_up(service, StartStep::Starting, why);
        } else if is.is_none() && service.cannot_start.is_none() && self.again.is_due(clock()) {
            self.start(service, clock);
        }
        true
    }

    /// Has its image here, or else starts it.
    fn start(&mut self, service: &AgentService, clock: impl Fn() -> Instant) {
        if self.image.kept(&service.image).is_none() {
            self.say_starting(service, StartStep::FetchingImage);
            match self.image.had(service, self.images.as_deref(), &self.floor, clock()) {
                // What it was told may have changed meanwhile: the next step starts it.
                Ok(_) => self.why = None,
                Err(why) => self.held_up(service, StartStep::FetchingImage, why),
            }
            return;
        }
        self.say_starting(service, StartStep::Starting);
        match self.started(service, clock()) {
            Ok(port) => {
                (self.why, self.again) = (None, Again::default());
                tracing::info!(service = self.id, port, "a service was started");
            }
            Err(why) => {
                self.again.failed(clock());
                self.held_up(service, StartStep::Starting, why);
            }
        }
    }

    /// Starts it on the port it has here, which it answers.
    fn started(&mut self, service: &AgentService, now: Instant) -> Result<u16, String> {
        let runs = self.image.had(service, self.images.as_deref(), &self.floor, now)?;
        let port = self.apps.service_port(&self.id)?;
        let spec = self.spec(service, runs, port);
        self.apps.runtime().start(&spec).map_err(|e| e.to_string())?;
        Ok(port)
    }

    /// Looks whether it listens, until it does. That is written beside its data first, then for the router, and only then
    /// said: `SaidAsWritten`.
    fn look(&mut self, service: &AgentService) {
        let ports = self.apps.service_ports();
        let Some(port) = ports.of(&self.id) else {
            let why = "it runs, and this server no longer knows on which port".to_owned();
            return self.held_up(service, StartStep::Starting, why);
        };
        if !self.listens {
            if let Err(why) = health::look(self.apps.runtime(), &self.id, &service.check, port) {
                self.why = Some(why.to_owned());
                return self.say_starting(service, StartStep::Starting);
            }
            if let Err(why) = self.folder.note_listened().and_then(|()| ports.listens(&self.id)) {
                return self.held_up(service, StartStep::Starting, why);
            }
            (self.why, self.listens) = (None, true);
            tracing::info!(service = self.id, port, "a service listens");
        }
        self.say(service, Stands::Running { port });
    }

    fn held_up(&mut self, service: &AgentService, step: StartStep, why: String) {
        if self.why.as_ref() != Some(&why) {
            let reason = fit(service, why.clone());
            tracing::warn!(service = self.id, %reason, "a service is held up as it starts");
        }
        self.why = Some(why);
        self.say_starting(service, step);
    }

    fn say_starting(&self, service: &AgentService, step: StartStep) {
        self.say(service, Stands::Starting { step, why: self.why.clone() });
    }

    /// Nothing is said of one that cannot be started: why is the control plane's own word (#2094 says what became of it).
    fn say(&self, service: &AgentService, stands: Stands) {
        if service.cannot_start.is_none() {
            self.services.saying.say(service, stands, None);
        }
    }

    /// How it runs: as its image does, or by its own command in place of that.
    fn spec(&self, service: &AgentService, image: ImageConfig, port: u16) -> ProcessSpec {
        let config = match service.command.as_slice() {
            [] => image,
            own => ImageConfig { entrypoint: own.to_vec(), cmd: Vec::new(), ..image },
        };
        let shown = |on_server, inside: &str| weft_ports::ServiceFolder { on_server, inside: inside.into() };
        let limits = service.limits;
        ProcessSpec {
            id: self.id.clone(),
            command: String::new(),
            build: self.folder.path().to_owned(),
            dir: self.folder.path().to_owned(),
            env: service.variables.clone().into_iter().collect(),
            limits: AppLimits {
                memory_mb: limits.memory_mb,
                cpu_millis: limits.cpu_millis,
                pids: limits.pids,
            },
            image: None,
            toolchain: Vec::new(),
            calls: None,
            service: Some(ServiceProcess {
                rootfs: self.folder.rootfs(),
                config,
                data: shown(self.folder.data(), &service.data),
                dumps: shown(self.folder.dumps(), DUMPS),
                port,
                listens: service.port,
            }),
        }
    }
}

#[cfg(test)]
#[path = "running_tests.rs"]
mod tests;
