//! Starting an app's process, or bringing it back from its snapshot, and waiting for a web process to listen
//! on its `PORT` before the router is told where it is.

use std::collections::BTreeSet;
use std::net::{Ipv4Addr, SocketAddr, TcpStream};
use std::time::{Duration, Instant};

use weft_adapter_crypto::IdentityKey;
use weft_application::WantedProcess;
use weft_contracts::{IDENTITY_KEY_FILE, IDENTITY_KEY_VARIABLE, Upstreams};
use weft_domain::{DeploySpec, ImageConfig};
use weft_ports::{ImageProcess, ProcessSpec, ProcessStatus};

use super::Apps;
use crate::listener::Owner;

/// How many ports a web process is tried on, each another program took from under it, before its start fails.
const PORTS_TO_TRY: usize = 3;

/// What a process is called in its app: its service, and which replica of it.
fn process_name(id: &str) -> &str {
    super::split_id(id).map_or(id, |(_, _, name)| name)
}

/// Why a web process is not serving.
#[derive(Debug)]
pub(super) enum NotServing {
    /// Another program has its port, so it cannot listen there: it goes on another.
    Taken(u16),
    /// It exited, or did not listen in time: the reason, with its output.
    Failed(String),
}

impl NotServing {
    fn reason(self, id: &str) -> String {
        match self {
            Self::Taken(port) => {
                format!("another program listens on port {port}, which {id} was to listen on")
            }
            Self::Failed(reason) => reason,
        }
    }
}

impl Apps {
    /// Starts a process from its build, a web process on a port of its own, and waits for it to listen: on another
    /// port when a program took the one picked before the app could listen on it, or before the network made for it
    /// (decision 0166), which listens there for it, could.
    pub(super) fn start(&self, process: &WantedProcess) -> Result<(), String> {
        self.start_reporting(process, None)
    }

    /// As `start`, and when `progress` is set, writes health wait markers into that build log (decision 0224).
    pub(super) fn start_reporting(
        &self,
        process: &WantedProcess,
        progress: Option<&std::path::Path>,
    ) -> Result<(), String> {
        if !process.is_web() {
            return self.start_worker(process, progress);
        }
        let mut taken = BTreeSet::new();
        for _ in 0..PORTS_TO_TRY {
            // Held until the app is known to listen on it, or does not.
            let claim = self.claim_port(&taken)?;
            let port = claim.port();
            let started = self.spawn(process, Some(port));
            let served = match started {
                Ok(()) => self.serving(process, port, progress),
                Err(why) if crate::app_ports::free(port) => return Err(why),
                Err(reason) => {
                    tracing::warn!(
                        project = process.project,
                        revision = process.revision,
                        process = process_name(&process.id),
                        port,
                        %reason,
                        "an app did not start on its port, which a program holds now"
                    );
                    Err(NotServing::Taken(port))
                }
            };
            match served {
                Ok(()) => return Ok(()),
                Err(NotServing::Taken(port)) => {
                    tracing::warn!(
                        project = process.project,
                        revision = process.revision,
                        process = process_name(&process.id),
                        port,
                        "another program listens on an app's port: starting it on another"
                    );
                    taken.insert(port);
                }
                Err(failed) => return Err(failed.reason(&process.id)),
            }
        }
        Err(format!("{}: another program took each of the {PORTS_TO_TRY} ports picked for it", process.id))
    }

    /// Starts a worker: no HTTP listen. An image worker still needs a loopback port so pasta can join its
    /// network (decision 0077 / 0206), but that port is never published to the router. Fails if an image
    /// worker exits during a short settle window; a Procfile worker starts as before.
    fn start_worker(
        &self,
        process: &WantedProcess,
        progress: Option<&std::path::Path>,
    ) -> Result<(), String> {
        let image =
            self.spec(&process.project, &process.revision).as_ref().is_some_and(|s| s.image.is_some());
        if !image {
            return self.spawn(process, None);
        }
        let mut taken = BTreeSet::new();
        for _ in 0..PORTS_TO_TRY {
            let claim = self.claim_port(&taken)?;
            let port = claim.port();
            match self.spawn(process, Some(port)) {
                Ok(()) => {
                    return self
                        .wait_until_stays_up(&process.id, progress)
                        .map_err(|why| why.reason(&process.id));
                }
                Err(why) if crate::app_ports::free(port) => return Err(why),
                Err(reason) => {
                    tracing::warn!(
                        project = process.project,
                        revision = process.revision,
                        process = process_name(&process.id),
                        port,
                        %reason,
                        "an app did not start on its port, which a program holds now"
                    );
                    taken.insert(port);
                }
            }
        }
        Err(format!("{}: another program took each of the {PORTS_TO_TRY} ports picked for it", process.id))
    }

    /// Starts `process` on `port`, if a web process; a started process begins a new output.
    fn spawn(&self, process: &WantedProcess, port: Option<u16>) -> Result<(), String> {
        let spec = self.process_spec(process, port)?;
        self.tell_of_memory_at_last(&process.id, true);
        self.keep_last_words(&process.id);
        self.runtime.start(&spec).map_err(|e| e.to_string())?;
        self.begins_output(&process.id);
        Ok(())
    }

    /// Brings a process back from its snapshot, on the port it had, held to its limits as they are now. Its
    /// output goes on where it was.
    pub(super) fn restore(&self, process: &WantedProcess, port: Option<u16>) -> Result<(), String> {
        let spec = self.process_spec(process, port)?;
        let image = self.snapshots.image(&process.id);
        self.runtime.restore(&spec, &image).map_err(|e| e.to_string())?;
        self.memory.begin(&process.id);
        port.map_or(Ok(()), |port| self.serving(process, port, None).map_err(|why| why.reason(&process.id)))
    }

    /// How a process runs: its command in its build, on the runtime its build ran on (decision 0090), with its
    /// revision's variables over those Vercel gives a running app (decision 0139), its `PORT`, and the server's
    /// public identity key, which checks who the router says opened the app (decision 0059).
    fn process_spec(&self, process: &WantedProcess, port: Option<u16>) -> Result<ProcessSpec, String> {
        let mut env = self.env(&process.project, &process.revision);
        crate::vercel_vars::under(&self.data_dir, &process.project, &process.revision, &mut env);
        if let Some(port) = port {
            env.insert("PORT".to_owned(), port.to_string());
        }
        match IdentityKey::kept_at(&self.data_dir.join(IDENTITY_KEY_FILE)) {
            Ok(key) => {
                env.insert(IDENTITY_KEY_VARIABLE.to_owned(), key.jwk());
            }
            Err(error) => {
                tracing::warn!(
                    project = process.project,
                    revision = process.revision,
                    process = process_name(&process.id),
                    variable = IDENTITY_KEY_VARIABLE,
                    %error,
                    "an app starts without a variable of Weft's"
                );
            }
        }
        let checkout = self.data_dir.join("builds").join(&process.project).join(&process.revision);
        let spec = self.spec(&process.project, &process.revision);
        let root = spec.as_ref().map(DeploySpec::root).transpose();
        let root = root.map_err(|e| format!("not starting {}: {e}", process.id))?.flatten();
        let mut dir = root.map_or_else(|| checkout.clone(), |root| checkout.join(root.as_str()));
        let toolchain = crate::toolchains::folders(self.toolchains(), spec.as_ref())
            .map_err(|why| format!("not starting {}: {why}", process.id))?;
        if let Some(spec) = spec.as_ref().filter(|_| process.is_web())
            && let Err(reason) = crate::preload::add(spec, &dir, &mut env)
        {
            tracing::warn!(
                project = process.project,
                revision = process.revision,
                process = process_name(&process.id),
                %reason,
                "an app starts without its functions in api/"
            );
        }
        // An image app (decision 0077), web or worker (decision 0206): a runtime with no containers runs its
        // command in the image's working directory, in its filesystem. A worker still gets a port for pasta.
        // ProcessRuntime refuses `image` so an ENTRYPOINT never becomes `sh -c` on the host (decision 0207).
        // Features still set `dir` to the FakeImageBuilder rootfs working directory for their harness stand-in.
        let image = match (spec.and_then(|spec| spec.image), port) {
            (Some(config), Some(port)) => {
                let rootfs = checkout.join(ImageConfig::ROOTFS);
                dir = rootfs.join(config.working_dir().trim_start_matches('/'));
                Some(ImageProcess { rootfs, config, port })
            }
            _ => None,
        };
        Ok(ProcessSpec {
            id: process.id.clone(),
            command: process.service.command.clone(),
            dir,
            build: checkout,
            env: env.into_iter().collect(),
            limits: self.held.limits(&Upstreams::key(&process.project, &process.revision)),
            image,
            toolchain,
            calls: self.calls_for(process),
            service: None,
        })
    }

    /// Waits for a web process to listen on its port, then publishes it; stops it if it does not, or if what
    /// listens there is another program.
    fn serving(
        &self,
        process: &WantedProcess,
        port: u16,
        progress: Option<&std::path::Path>,
    ) -> Result<(), NotServing> {
        if let Err(reason) = self.wait_until_listening(&process.id, port, progress) {
            let again = self.is_kept_up(&process.project, &process.revision);
            self.tell_of_memory_at_last(&process.id, again);
            self.stop(&process.id);
            return Err(reason);
        }
        let key = Upstreams::key(&process.project, &process.revision);
        self.listening().insert(process.id.clone(), (key, port));
        self.down().remove(&process.id);
        self.remember();
        Ok(())
    }

    /// How long an image worker must stay running after spawn before its start counts as clean (decision 0206).
    const WORKER_SETTLE: Duration = Duration::from_millis(200);

    /// Waits until a worker is still running after [`Self::WORKER_SETTLE`], or fails if it exits first.
    fn wait_until_stays_up(&self, id: &str, progress: Option<&std::path::Path>) -> Result<(), NotServing> {
        let started = Instant::now();
        let settle = Self::WORKER_SETTLE.min(self.start_timeout);
        if let Some(log) = progress {
            crate::work::say(log, "weft:progress step=health sub=Waiting for worker to stay up");
        }
        loop {
            // Not told what runs, it asks again: a worker that serves is not stopped for a listing that failed.
            let listed = self.runtime.processes();
            let told = listed.is_ok();
            let status = listed.into_iter().flatten().find(|(found, _)| found == id);
            match status.as_ref().map(|(_, status)| status) {
                Some(ProcessStatus::Exited { code, output_tail }) => {
                    let code = code.map_or_else(String::new, |code| format!(" with code {code}"));
                    return Err(NotServing::Failed(format!(
                        "the worker process exited{code} during startup:\n{output_tail}"
                    )));
                }
                Some(ProcessStatus::Running) if started.elapsed() >= settle => return Ok(()),
                None if told && started.elapsed() >= settle => {
                    return Err(NotServing::Failed(
                        "the worker process was never seen running after start".to_owned(),
                    ));
                }
                Some(ProcessStatus::Running) | None => {}
            }
            if started.elapsed() >= self.start_timeout {
                let untold =
                    || NotServing::Failed("the runtime could not tell whether the worker runs".to_owned());
                return if told { Ok(()) } else { Err(untold()) };
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    /// Waits for a web process to accept connections on its port, on a socket of its own; fails, with its output,
    /// if it exits first or takes longer than the start timeout, and at once if another program listens there. In
    /// a network of its own (an image app's), what joins it to the server's answers there at once, so the runtime
    /// says when it listens inside.
    fn wait_until_listening(
        &self,
        id: &str,
        port: u16,
        progress: Option<&std::path::Path>,
    ) -> Result<(), NotServing> {
        let address = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
        let started = Instant::now();
        let mut attempt = 0_u32;
        let mut last_said = Instant::now() - Duration::from_secs(10);
        if let Some(log) = progress {
            crate::work::say(log, &format!("weft:progress step=health sub=Waiting on {port}"));
        }
        loop {
            match self.runtime.listening(id) {
                Some(true) => return Ok(()),
                None if TcpStream::connect_timeout(&address, Duration::from_millis(200)).is_ok() => {
                    match crate::listener::owner(port, self.runtime.pids(id).as_deref()) {
                        Owner::Ours | Owner::Unknown => return Ok(()),
                        Owner::Stranger => return Err(NotServing::Taken(port)),
                        // Not the app, and gone: the app is waited for (`specs/tla/AppPorts.tla`).
                        Owner::Nobody => {}
                    }
                }
                Some(false) | None => {}
            }
            let mut listed = self.runtime.processes().into_iter().flatten();
            let exited = listed.find_map(|(found, status)| match status {
                ProcessStatus::Exited { code, output_tail } if found == id => Some((code, output_tail)),
                _ => None,
            });
            let over = |mb: u64, output: &str| {
                NotServing::Failed(format!(
                    "the web process went over its {mb} MB of memory before listening on its PORT:\n{output}"
                ))
            };
            if let Some((code, output)) = exited {
                if let Some(mb) = self.over_memory(id) {
                    return Err(over(mb, &output));
                }
                // It ended as it could not listen: whoever has its port need not answer there, or not any more. In a
                // network of its own nobody can take it, and what joins that to the server's may still be there.
                if self.runtime.listening(id).is_none() && !crate::app_ports::free(port) {
                    return Err(NotServing::Taken(port));
                }
                let code = code.map_or_else(String::new, |code| format!(" with code {code}"));
                return Err(NotServing::Failed(format!(
                    "the web process exited{code} before listening on its PORT:\n{output}"
                )));
            }
            if started.elapsed() >= self.start_timeout {
                let output = self.runtime.output_tail(id);
                // Itself, or what it started and waits for: either way it is why nothing listens.
                if let Some(mb) = self.over_memory(id) {
                    return Err(over(mb, &output));
                }
                return Err(NotServing::Failed(format!(
                    "the web process did not listen on its PORT ({port}) within {}s:\n{output}",
                    self.start_timeout.as_secs()
                )));
            }
            if let Some(log) = progress
                && last_said.elapsed() >= Duration::from_secs(3)
            {
                attempt = attempt.saturating_add(1);
                last_said = Instant::now();
                crate::work::say(
                    log,
                    &format!(
                        "weft:progress step=health sub=Waiting on {port} retry={attempt} reason=not listening yet"
                    ),
                );
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    }
}

#[cfg(test)]
#[path = "starting_port_tests.rs"]
mod starting_port_tests;

#[cfg(test)]
#[path = "starting_worker_tests.rs"]
mod starting_worker_tests;
