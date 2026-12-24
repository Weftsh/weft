//! Freezing idle apps and waking them (decision 0017), as `specs/tla/FreezeWake.tla` checks it. The router
//! sees every request, so it decides: an app open with nothing in flight or held, idle past its route's
//! limit, is marked frozen and only then is the agent asked to freeze it. A request for a frozen app is held
//! while the agent wakes it; a wake is sent only once the freeze is answered, one command per app at a
//! time. Modes change only as `weft_domain::MODE_TRANSITIONS` allows.
//!
//! Until the agent answers this router's hello, nothing is known to be open: requests wait.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::future::Future;
use std::path::PathBuf;
use std::pin::Pin;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use weft_contracts::{AgentAnswer, AgentCommand, SeenApp};
use weft_domain::{AppMode, ModeEvent, Timestamp, next_mode, should_freeze};

/// How the router reaches the agent beside it.
pub trait AgentLink: Send + Sync {
    fn send(
        &self,
        command: AgentCommand,
    ) -> Pin<Box<dyn Future<Output = Result<AgentAnswer, String>> + Send + '_>>;
}

/// The agent's Unix socket: one connection a command.
#[derive(Debug, Clone)]
pub struct UnixAgent {
    path: PathBuf,
}

impl UnixAgent {
    pub fn at(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into() }
    }
}

impl AgentLink for UnixAgent {
    fn send(
        &self,
        command: AgentCommand,
    ) -> Pin<Box<dyn Future<Output = Result<AgentAnswer, String>> + Send + '_>> {
        Box::pin(async move {
            let failed = |e: std::io::Error| format!("the agent did not answer: {e}");
            let mut stream = tokio::net::UnixStream::connect(&self.path).await.map_err(failed)?;
            let mut line = serde_json::to_string(&command).map_err(|e| e.to_string())?;
            line.push('\n');
            stream.write_all(line.as_bytes()).await.map_err(failed)?;
            let mut answer = String::new();
            BufReader::new(stream).read_line(&mut answer).await.map_err(failed)?;
            serde_json::from_str(&answer).map_err(|e| format!("the agent's answer is not one: {e}"))
        })
    }
}

#[derive(Debug)]
struct App {
    mode: AppMode,
    in_flight: usize,
    held: usize,
    last_request: Timestamp,
    /// A freeze or wake is out and not answered yet.
    busy: bool,
    /// How many wakes failed, and why the last one did: held requests learn of a failure by the count.
    failures: u64,
    failure: String,
}

#[derive(Debug, Default)]
struct Apps {
    /// The apps frozen when the agent answered this router's hello; `None` until it has.
    frozen_at_hello: Option<BTreeSet<String>>,
    apps: HashMap<String, App>,
}

impl Apps {
    fn app(&mut self, key: &str, now: Timestamp) -> &mut App {
        let mode = match &self.frozen_at_hello {
            None => AppMode::Starting,
            Some(frozen) if frozen.contains(key) => AppMode::Frozen,
            Some(_) => AppMode::Open,
        };
        self.apps.entry(key.to_owned()).or_insert(App {
            mode,
            in_flight: 0,
            held: 0,
            last_request: now,
            busy: false,
            failures: 0,
            failure: String::new(),
        })
    }
}

fn go(app: &mut App, event: ModeEvent) {
    if let Ok(mode) = next_mode(app.mode, event) {
        app.mode = mode;
    }
}

/// What became of a request for an app.
#[derive(Debug)]
pub(crate) enum Admission {
    /// The app is open: send it on, and keep the guard until the answer has gone back.
    Go(InFlight),
    /// Still waking when the wait ran out.
    StillWaking,
    /// The agent could not start it.
    Failed(String),
}

/// What became of an uptime check of an app.
#[derive(Debug)]
pub(crate) enum CheckAdmission {
    /// The app is open: send the check on, and keep the guard until the answer has gone back.
    Go(InFlight),
    /// Frozen or waking: the router answers for it, and does not wake it.
    Asleep,
    /// The agent has not said what is frozen yet.
    NotReady,
}

pub struct Lifecycle {
    link: Box<dyn AgentLink>,
    boot: String,
    apps: Mutex<Apps>,
    changed: tokio::sync::Notify,
}

impl std::fmt::Debug for Lifecycle {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Lifecycle").field("boot", &self.boot).finish_non_exhaustive()
    }
}

/// A request held for an app that is not open yet: while one is, the app is not frozen. It counts until dropped, as
/// a visitor who leaves while the app wakes takes the request with them, wherever it waits.
struct Holding {
    lifecycle: Arc<Lifecycle>,
    key: String,
    /// How many of the app's wakes had failed when it came: one more, and its own has.
    failures: u64,
}

impl Drop for Holding {
    fn drop(&mut self) {
        if let Some(app) = self.lifecycle.lock().apps.get_mut(&self.key) {
            app.held = app.held.saturating_sub(1);
        }
    }
}

/// A request in flight to an app: while one is, the app is not frozen.
pub(crate) struct InFlight {
    lifecycle: Arc<Lifecycle>,
    key: String,
    clock: Arc<dyn weft_ports::Clock>,
    /// Whether it counts as a visit, putting off the app's freeze; an uptime check does not.
    visit: bool,
}

impl std::fmt::Debug for InFlight {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("InFlight").field("key", &self.key).finish_non_exhaustive()
    }
}

impl Drop for InFlight {
    fn drop(&mut self) {
        let now = self.clock.now();
        let mut apps = self.lifecycle.lock();
        if let Some(app) = apps.apps.get_mut(&self.key) {
            app.in_flight = app.in_flight.saturating_sub(1);
            if self.visit {
                app.last_request = now;
            }
        }
    }
}

impl Lifecycle {
    pub fn new(link: impl AgentLink + 'static, boot: String) -> Self {
        Self { link: Box::new(link), boot, apps: Mutex::default(), changed: tokio::sync::Notify::new() }
    }

    fn lock(&self) -> MutexGuard<'_, Apps> {
        self.apps.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The agent beside this router, for what goes through it besides freezes and wakes (decision 0101).
    pub(crate) fn agent(&self) -> &dyn AgentLink {
        self.link.as_ref()
    }

    /// Each app this router has seen, its mode and last visit, for the agent to send on (decision 0097).
    pub fn seen(&self) -> BTreeMap<String, SeenApp> {
        let word = |mode| match mode {
            AppMode::Starting => "starting",
            AppMode::Open => "open",
            AppMode::Frozen => "frozen",
            AppMode::Waking => "waking",
        };
        let apps = self.lock();
        apps.apps
            .iter()
            .map(|(key, app)| {
                (
                    key.clone(),
                    SeenApp { mode: word(app.mode).to_owned(), last_visit: app.last_request.as_millis() },
                )
            })
            .collect()
    }

    /// Lets go of the apps not among `revisions`, but for any in use or with a freeze or wake on its way.
    pub(crate) fn keep_only(&self, revisions: &crate::rounds::Revisions) {
        self.lock().apps.retain(|key, a| a.busy || a.in_flight > 0 || a.held > 0 || revisions.keep(key));
    }

    /// Says hello until the agent answers, then opens what is not frozen.
    pub async fn hello(&self) {
        loop {
            match self.link.send(AgentCommand::Hello { boot: self.boot.clone() }).await {
                Ok(AgentAnswer::Hello { frozen }) => return self.heard(frozen),
                Ok(other) => tracing::warn!(reason = ?other, "the agent said no hello back; asking again"),
                Err(reason) => tracing::warn!(reason, "the agent did not answer a hello; asking again"),
            }
            tokio::time::sleep(Duration::from_secs(1)).await;
        }
    }

    /// Whether the agent has answered this router's hello.
    pub(crate) fn has_heard(&self) -> bool {
        self.lock().frozen_at_hello.is_some()
    }

    /// The agent answered this router's hello with the apps frozen now: apps still starting open, or stay
    /// frozen. An app the router already serves keeps its mode (the table has no hello from it).
    fn heard(&self, frozen: Vec<String>) {
        let frozen: BTreeSet<String> = frozen.into_iter().collect();
        let mut apps = self.lock();
        for (key, app) in &mut apps.apps {
            go(app, if frozen.contains(key) { ModeEvent::HelloFrozen } else { ModeEvent::Hello });
        }
        apps.frozen_at_hello = Some(frozen);
        drop(apps);
        self.changed.notify_waiters();
    }

    /// Has the agent freeze or wake an app, or says why it did not. An agent that restarted has heard no hello since and does nothing until it
    /// has: the router says hello again and sends the command once more (`SayAgain` in
    /// `specs/tla/FreezeWake.tla`), or it would refuse every command until the router restarted.
    async fn command(&self, command: AgentCommand) -> Result<(), String> {
        let mut answer = self.link.send(command.clone()).await?;
        if answer == AgentAnswer::Unheard {
            match self.link.send(AgentCommand::Hello { boot: self.boot.clone() }).await? {
                AgentAnswer::Hello { frozen } => self.heard(frozen),
                other => return Err(format!("the agent answered a hello with {other:?}")),
            }
            answer = self.link.send(command).await?;
        }
        match answer {
            AgentAnswer::Done => Ok(()),
            AgentAnswer::Failed { reason } => Err(reason),
            other => Err(format!("the agent answered {other:?}")),
        }
    }

    /// Waits until `key` is open (waking it if it is frozen), up to `wait`.
    pub(crate) async fn admit(
        self: &Arc<Self>,
        key: &str,
        clock: &Arc<dyn weft_ports::Clock>,
        wait: Duration,
    ) -> Admission {
        let deadline = tokio::time::Instant::now() + wait;
        // Dropped once `apps` is let go of, which its drop takes: an app opening has the request in flight before it is
        // no longer held, and never neither.
        let mut holding: Option<Holding> = None;
        loop {
            let changed = self.changed.notified();
            tokio::pin!(changed);
            changed.as_mut().enable();
            {
                let mut apps = self.lock();
                let app = apps.app(key, clock.now());
                app.last_request = clock.now();
                if app.mode == AppMode::Open {
                    app.in_flight += 1;
                    let (lifecycle, key, clock) = (Arc::clone(self), key.to_owned(), Arc::clone(clock));
                    return Admission::Go(InFlight { lifecycle, key, clock, visit: true });
                }
                if holding.as_ref().is_some_and(|held| app.failures > held.failures) {
                    return Admission::Failed(app.failure.clone());
                }
                if app.mode == AppMode::Frozen && !app.busy {
                    go(app, ModeEvent::Wake);
                    app.busy = true;
                    tokio::spawn(Arc::clone(self).wake(key.to_owned()));
                }
                if holding.is_none() {
                    app.held += 1;
                    let failures = app.failures;
                    holding = Some(Holding { lifecycle: Arc::clone(self), key: key.to_owned(), failures });
                }
            }
            if tokio::time::timeout_at(deadline, changed).await.is_err() {
                return Admission::StillWaking;
            }
        }
    }

    /// An uptime check of `key` (decision 0055), once the agent has said what is frozen (up to `wait`): let
    /// through to an open app, held in flight like any request but not counted as a visit, since a check every
    /// minute must not keep an idle app from freezing; never waking one that is asleep.
    pub(crate) async fn admit_check(
        self: &Arc<Self>,
        key: &str,
        clock: &Arc<dyn weft_ports::Clock>,
        wait: Duration,
    ) -> CheckAdmission {
        let deadline = tokio::time::Instant::now() + wait;
        loop {
            let changed = self.changed.notified();
            tokio::pin!(changed);
            changed.as_mut().enable();
            {
                let mut apps = self.lock();
                let app = apps.app(key, clock.now());
                match app.mode {
                    AppMode::Open => {
                        app.in_flight += 1;
                        let (lifecycle, key, clock) = (Arc::clone(self), key.to_owned(), Arc::clone(clock));
                        return CheckAdmission::Go(InFlight { lifecycle, key, clock, visit: false });
                    }
                    AppMode::Frozen | AppMode::Waking => return CheckAdmission::Asleep,
                    AppMode::Starting => {}
                }
            }
            if tokio::time::timeout_at(deadline, changed).await.is_err() {
                return CheckAdmission::NotReady;
            }
        }
    }

    /// Asks the agent to wake `key`; what was held goes on, or learns it failed.
    async fn wake(self: Arc<Self>, key: String) {
        let answer = self.command(AgentCommand::Wake { boot: self.boot.clone(), app: key.clone() }).await;
        let mut apps = self.lock();
        if let Some(app) = apps.apps.get_mut(&key) {
            app.busy = false;
            match answer {
                Ok(()) => go(app, ModeEvent::Woken),
                Err(reason) => {
                    go(app, ModeEvent::WakeFailed);
                    app.failures += 1;
                    app.failure = reason;
                }
            }
        }
        drop(apps);
        self.changed.notify_waiters();
    }

    /// Freezes every app `apps` names (with its limit) that has been idle past it. Apps seen for the first
    /// time count as idle from now.
    pub async fn freeze_idle(&self, apps: &[(String, Option<Duration>)], now: Timestamp) {
        let idle: Vec<String> = {
            let mut known = self.lock();
            let mut idle = Vec::new();
            for (key, limit) in apps {
                let app = known.app(key, now);
                if !app.busy
                    && should_freeze(app.mode, app.in_flight, app.held, app.last_request, now, *limit)
                {
                    go(app, ModeEvent::Idle);
                    app.busy = true;
                    idle.push(key.clone());
                }
            }
            idle
        };
        for key in idle {
            let answer =
                self.command(AgentCommand::Freeze { boot: self.boot.clone(), app: key.clone() }).await;
            // Anything but done leaves it marked frozen: the next request wakes it, which finds it running.
            if let Err(reason) = answer {
                let (project, revision) = key.split_once('/').unwrap_or((&key, ""));
                tracing::warn!(project, revision, reason, "an idle app was not frozen");
            }
            if let Some(app) = self.lock().apps.get_mut(&key) {
                app.busy = false;
            }
            self.changed.notify_waiters();
        }
    }
}
