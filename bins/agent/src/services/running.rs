//! Each service this server is told to run, on a thread of its own, so that none holds up an app, a job or another
//! service: its image is fetched, it is started on its port, and looked at until it listens. A step is one of the
//! agent's in `specs/tla/ServiceRuns.tla`, judged on what was told last and on what the runtime says runs now, never on
//! what an earlier step or an earlier agent did: so one that runs already is taken over.

use std::collections::BTreeSet;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};
use std::time::Instant;

use weft_application::{ServiceKnown, ServiceNews, ServiceTodo};
use weft_contracts::AgentService;
use weft_domain::{AppLimits, ImageConfig};
use weft_ports::{ImageBuilder, ProcessSpec, ProcessStatus, ServiceProcess};

use super::folders::ServiceFolder;
use super::image::ServiceImage;
use super::restarting::{Printed, Upkeep};
use super::saying::Stands;
use super::stopping::Going;
use super::work::Works;
use super::{Services, health};
use crate::Agent;
use crate::apps::Apps;
use crate::beside::Beside;
use crate::disk_floor::FloorWatch;
use crate::held::EVERY;
use crate::lasting::lasting;
use crate::shelf::Opener;

/// Where a service finds the folder for its dumps in its container.
pub(super) const DUMPS: &str = "/var/lib/weft-dumps";

/// The services that have a thread, by id.
#[derive(Debug, Default)]
pub(crate) struct Threads(Mutex<BTreeSet<String>>);

impl Threads {
    fn held(&self) -> MutexGuard<'_, BTreeSet<String>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Agent {
    /// Gives each service it was told to run a thread, unless it has one, and each that is here and not to run
    /// (`stopping`). Each lasts until its service is not to run and that is done, or `on` is dropped; one that panicked
    /// is made again at the next look.
    pub(crate) fn run_services(&self, on: &Arc<()>) {
        let Some(told) = self.services.told.last() else { return };
        let to_run = told.services.iter().map(|service| service.id.clone());
        for id in &to_run.chain(self.to_put_away(&told)).collect::<Vec<_>>() {
            if !self.services.threads.held().insert(id.clone()) {
                continue;
            }
            let running = match Running::of(self, id) {
                Ok(running) => running,
                Err(reason) => {
                    // It keeps its place among the threads, so this is said once.
                    tracing::error!(service = id, %reason, "a service is left as it is: its id is none");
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
pub(super) struct Running {
    pub(super) id: String,
    pub(super) apps: Arc<Apps>,
    pub(super) services: Arc<Services>,
    pub(super) images: Option<Arc<dyn ImageBuilder>>,
    pub(super) floor: Arc<FloorWatch>,
    pub(super) folder: ServiceFolder,
    pub(super) image: ServiceImage,
    /// Counts only once `is_known`.
    pub(super) upkeep: Upkeep,
    /// Whether what the agents before this one wrote down of it was read.
    pub(super) is_known: bool,
    pub(super) printed: Printed,
    /// Whether it ran at the last look; `None` until this agent has looked. An end is told to the rule once.
    pub(super) runs: Option<bool>,
    /// What this agent finds wrong with one that runs.
    pub(super) trouble: Option<String>,
    /// Why the router could not be told yet that it ended: until then it is not started.
    pub(super) unsettled: Option<String>,
    /// Why the disk floor stopped it, while it may not start yet.
    pub(super) filled: Option<String>,
    pub(super) said: Option<Stands>,
    /// What it had printed when it was first said to have stopped while it runs.
    pub(super) quoted: Option<String>,
    pub(super) works: Works,
    pub(super) going: Going,
    /// Opens the bucket a backup goes to.
    pub(super) buckets: Opener,
    pub(super) beside: Beside,
}

impl Running {
    pub(super) fn of(agent: &Agent, id: &str) -> Result<Self, String> {
        let folder = ServiceFolder::of(&agent.config.data_dir, id).map_err(|e| e.to_string())?;
        Ok(Self {
            id: id.to_owned(),
            apps: Arc::clone(&agent.apps),
            services: Arc::clone(&agent.services),
            images: agent.images.clone(),
            floor: Arc::clone(&agent.floor),
            image: ServiceImage::of(folder.clone()),
            upkeep: Upkeep::new(ServiceKnown::NeverListened),
            is_known: false,
            folder,
            printed: Printed::default(),
            runs: None,
            trouble: None,
            unsettled: None,
            filled: None,
            said: None,
            quoted: None,
            works: Works::default(),
            going: Going::default(),
            buckets: Arc::clone(&agent.buckets),
            beside: agent.threads_beside(),
        })
    }

    /// A step every second, each on what was told last.
    fn until_gone(mut self, on: &Weak<()>) {
        while on.strong_count() > 0 && self.step(Instant::now) {
            std::thread::sleep(EVERY);
        }
    }

    /// Does the one thing that is next for the service. False when the server was told nothing yet, or not to run it and
    /// that is done.
    pub(super) fn step(&mut self, clock: impl Fn() -> Instant) -> bool {
        let Some(told) = self.services.told.last() else { return false };
        let Some(service) = told.services.iter().find(|service| service.id == self.id) else {
            return self.put_away(told.deleted.contains(&self.id), clock);
        };
        if !self.knows(service) {
            return true;
        }
        // While the runtime cannot say what runs, it may run.
        let Ok(listed) = self.apps.runtime().processes() else { return true };
        let is = listed.into_iter().find_map(|(id, is)| (id == self.id).then_some(is));
        if !self.works.starts_anew() && !self.folder.is_settled() {
            // An agent before this one left two folders. What runs is looked at again at the next look.
            self.settles(service, clock());
            return true;
        }
        let started_anew = self.works.starts_anew();
        self.tend_work(service, is == Some(ProcessStatus::Running), clock());
        if started_anew || self.works.starts_anew() {
            // Until it ended, the restore alone starts and stops it.
            if self.works.starts_anew() {
                self.say_it_starts_anew(service);
            }
            return true;
        }
        if self.upkeep.is_given_up() {
            // Also one whose container came late, from a start that an earlier agent asked for.
            if is.is_some() || !matches!(self.said, Some(Stands::Failed { .. })) {
                self.tell(service, ServiceNews::Nothing, clock());
            }
            return true;
        }
        if self.stays_stopped(is.is_some()) {
            self.tell(service, ServiceNews::Stopped, clock());
            return true;
        }
        if is.is_some() {
            self.printed.read(self.apps.runtime(), &self.id);
        }
        if is == Some(ProcessStatus::Running) {
            self.runs = Some(true);
            let news = self.look(service);
            self.tell(service, news, clock());
            return true;
        }
        let ended = self.ended(service, is.as_ref());
        (self.runs, self.trouble) = (Some(false), None);
        self.unsettled = self.apps.service_ports().ended(&self.id).err();
        let news = ended.as_deref().map_or(ServiceNews::Nothing, ServiceNews::Ended);
        if self.tell(service, news, clock()) == ServiceTodo::Start {
            self.start(service, is.is_some(), clock);
        }
        true
    }

    /// Why it ended, once for each end. An agent that starts tells one that it finds, too.
    fn ended(&self, service: &AgentService, is: Option<&ProcessStatus>) -> Option<String> {
        match is {
            Some(ProcessStatus::Exited { code, output_tail }) if self.runs != Some(false) => {
                Some(self.printed.why_ended(service, *code, output_tail))
            }
            None if self.runs == Some(true) => Some("its container is gone".to_owned()),
            _ => None,
        }
    }

    /// Has its image here, or else starts it, once the container of one that `exited` is gone.
    fn start(&mut self, service: &AgentService, exited: bool, clock: impl Fn() -> Instant) {
        if self.image.kept(&service.image).is_none() {
            if !self.image.is_due(&service.image, clock()) {
                return;
            }
            self.tell(service, ServiceNews::Fetching, clock());
            let had = self.image.had(service, self.images.as_deref(), &self.floor, clock());
            // What it was told may have changed meanwhile: the next step starts it.
            let news = had.as_ref().map_or_else(|why| ServiceNews::NotFetched(why), |_| ServiceNews::Fetched);
            self.tell(service, news, clock());
            return;
        }
        let services = Arc::clone(&self.services);
        let _turn = services.turns.of(&self.id);
        if self.folder.filled().is_some() {
            // The floor stopped it since this look began: the next one says so.
            return;
        }
        match self.started(service, exited, clock()) {
            Ok(port) => {
                self.runs = Some(true);
                tracing::info!(service = self.id, port, "a service was started");
            }
            Err(why) => {
                self.tell(service, ServiceNews::Ended(&why), clock());
            }
        }
    }

    /// Starts it on the port it has here, which it answers, and on its data.
    fn started(&mut self, service: &AgentService, exited: bool, now: Instant) -> Result<u16, String> {
        let runs = self.image.had(service, self.images.as_deref(), &self.floor, now)?;
        if exited {
            // What joined its network to the server's may hold its port until then (`Apps::service_port`).
            self.apps.runtime().stop(&self.id).map_err(|e| e.to_string())?;
        }
        let port = self.apps.service_port(&self.id)?;
        let spec = self.spec(service, runs, port);
        self.printed = Printed::default();
        self.apps.runtime().start(&spec).map_err(|e| e.to_string())?;
        Ok(port)
    }

    /// Looks whether it listens. That is written beside its data first, then for the router, and only then said:
    /// `SaidAsWritten`.
    fn look(&mut self, service: &AgentService) -> ServiceNews<'static> {
        let ports = self.apps.service_ports();
        let listens = ports
            .of(&self.id)
            .ok_or_else(|| "it runs, and this server no longer knows on which port".to_owned())
            .and_then(|port| {
                health::look(self.apps.runtime(), &self.id, &service.check, port).map_err(str::to_owned)
            })
            .and_then(|()| self.folder.note_listened());
        match listens {
            // Once that is written it has listened, whether or not the router could be told.
            Ok(()) => {
                self.trouble = ports.listens(&self.id).err();
                ServiceNews::Listens
            }
            Err(why) => {
                self.trouble = Some(why);
                ServiceNews::Runs
            }
        }
    }

    /// How it runs: as its image does, or by its own command in place of that.
    pub(super) fn spec(&self, service: &AgentService, image: ImageConfig, port: u16) -> ProcessSpec {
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
pub(super) mod tests;
