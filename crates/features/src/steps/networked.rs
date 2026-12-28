//! What `private-networks.feature` runs on (decision 0167): a server whose runtime gives each app a network of its
//! own, several repositories for its projects, and apps that call each other and say who called them.
//!
//! The apps run as plain processes, as every scenario's do, so nothing here gives them a network: a call one makes is
//! what its network would carry, sent by the steps straight to the caller port the agent gave its revision, which is
//! the port the runtime forwards `http://<project>.internal` to. So everything past the app's own network is real:
//! the agent's caller ports, the router listening on each, its reach check and the header it signs.

use std::path::Path;

use weft_adapter_fakes::FixtureSource;
use weft_adapter_process::ProcessRuntime;
use weft_domain::{AppLimits, RepoRef, RepoToken};
use weft_ports::{
    Fetched, HeldTo, MemoryStops, ProcessSpec, ProcessStatus, Runtime, RuntimeError, Source, SourceError,
    Usage,
};

use super::over_memory::Memory;

/// Features harness over `ProcessRuntime`. `FakeImageBuilder` exports a host-runnable rootfs (decision 0077);
/// production `ProcessRuntime` refuses `ProcessSpec.image` (decision 0207), so this stand-in clears that marker
/// and runs the image command in the exported rootfs working directory — never in production agent code.
/// Plain processes are held to no memory either, so what the kernel would count of theirs is the scenario's (`Memory`).
struct FeaturesRuntime<R>(R, Memory);

impl<R: Runtime> Runtime for FeaturesRuntime<R> {
    fn start(&self, spec: &ProcessSpec) -> Result<(), RuntimeError> {
        self.0.start(&without_image(spec))?;
        self.1.started(spec);
        Ok(())
    }

    fn stop(&self, id: &str) -> Result<(), RuntimeError> {
        self.0.stop(id)
    }

    fn limit(&self, id: &str, limits: AppLimits) -> Result<(), RuntimeError> {
        self.0.limit(id, limits)?;
        self.1.limited(id, limits);
        Ok(())
    }

    fn processes(&self) -> Result<Vec<(String, ProcessStatus)>, RuntimeError> {
        self.0.processes()
    }

    fn output_tail(&self, id: &str) -> String {
        self.0.output_tail(id)
    }

    fn read_output(&self, id: &str, from: u64) -> (String, u64) {
        self.0.read_output(id, from)
    }

    fn output_bytes(&self, id: &str) -> Option<u64> {
        self.0.output_bytes(id)
    }

    fn hand_over(&self) {
        self.0.hand_over();
    }

    fn usage(&self, id: &str) -> Option<Usage> {
        self.0.usage(id)
    }

    fn memory_stops(&self, id: &str) -> Option<MemoryStops> {
        self.1.stops(id)
    }

    fn held_to(&self, id: &str) -> Option<HeldTo> {
        self.1.held_to(id)
    }

    fn pids(&self, id: &str) -> Option<Vec<u32>> {
        self.0.pids(id)
    }

    fn listening(&self, id: &str) -> Option<bool> {
        self.0.listening(id)
    }

    fn takes_calls(&self) -> bool {
        self.0.takes_calls()
    }

    fn snapshots(&self) -> Result<(), String> {
        self.0.snapshots()
    }

    fn checkpoint(&self, id: &str, image: &Path) -> Result<(), RuntimeError> {
        self.0.checkpoint(id, image)
    }

    fn restore(&self, spec: &ProcessSpec, image: &Path) -> Result<(), RuntimeError> {
        self.0.restore(&without_image(spec), image)
    }

    fn forget_snapshot(&self, id: &str) -> Result<(), RuntimeError> {
        self.0.forget_snapshot(id)
    }
}

fn without_image(spec: &ProcessSpec) -> ProcessSpec {
    let mut run = spec.clone();
    run.image = None;
    run
}

/// The process runtime, saying it takes calls as a runtime that gives each app a network of its own does.
struct TakingCalls(ProcessRuntime);

impl Runtime for TakingCalls {
    fn start(&self, spec: &ProcessSpec) -> Result<(), RuntimeError> {
        self.0.start(spec)
    }

    fn stop(&self, id: &str) -> Result<(), RuntimeError> {
        self.0.stop(id)
    }

    fn limit(&self, id: &str, limits: AppLimits) -> Result<(), RuntimeError> {
        self.0.limit(id, limits)
    }

    fn processes(&self) -> Result<Vec<(String, ProcessStatus)>, RuntimeError> {
        self.0.processes()
    }

    fn output_tail(&self, id: &str) -> String {
        self.0.output_tail(id)
    }

    fn read_output(&self, id: &str, from: u64) -> (String, u64) {
        self.0.read_output(id, from)
    }

    fn output_bytes(&self, id: &str) -> Option<u64> {
        self.0.output_bytes(id)
    }

    fn hand_over(&self) {
        self.0.hand_over();
    }

    fn usage(&self, id: &str) -> Option<Usage> {
        self.0.usage(id)
    }

    fn held_to(&self, id: &str) -> Option<HeldTo> {
        self.0.held_to(id)
    }

    fn pids(&self, id: &str) -> Option<Vec<u32>> {
        self.0.pids(id)
    }

    fn listening(&self, id: &str) -> Option<bool> {
        self.0.listening(id)
    }

    fn takes_calls(&self) -> bool {
        true
    }

    fn snapshots(&self) -> Result<(), String> {
        self.0.snapshots()
    }

    fn checkpoint(&self, id: &str, image: &Path) -> Result<(), RuntimeError> {
        self.0.checkpoint(id, image)
    }

    fn restore(&self, spec: &ProcessSpec, image: &Path) -> Result<(), RuntimeError> {
        self.0.restore(spec, image)
    }

    fn forget_snapshot(&self, id: &str) -> Result<(), RuntimeError> {
        self.0.forget_snapshot(id)
    }
}

/// The runtime a scenario's server runs its apps with: one that takes calls where its apps have networks of their own.
pub(super) fn runtime(
    processes: ProcessRuntime,
    calls: bool,
    memory: Memory,
) -> Box<dyn Runtime + Send + Sync> {
    if calls {
        Box::new(FeaturesRuntime(TakingCalls(processes), memory))
    } else {
        Box::new(FeaturesRuntime(processes, memory))
    }
}

/// Several repositories, one per project, as GitHub holds them: a fetch reads the one it names.
#[derive(Debug, Clone, Default)]
pub(crate) struct Repositories(Vec<(String, FixtureSource)>);

impl Repositories {
    pub(crate) fn add(&mut self, repo: &str, files: &[(String, String)]) {
        let files: Vec<(&str, &str)> = files.iter().map(|(p, t)| (p.as_str(), t.as_str())).collect();
        self.0.push((repo.to_owned(), FixtureSource::new(repo, &files)));
    }

    /// Replaces `repo`'s files, as a new commit on its one branch would: every clone of these repositories sees it.
    pub(crate) fn commit(&self, repo: &str, files: &[(String, String)]) {
        let files: Vec<(&str, &str)> = files.iter().map(|(p, t)| (p.as_str(), t.as_str())).collect();
        let (_, source) = self.0.iter().find(|(name, _)| name == repo).unwrap_or_else(|| panic!("no {repo}"));
        source.commit(&files);
    }
}

impl Source for Repositories {
    fn fetch(
        &self,
        repo: &RepoRef,
        branch: &str,
        commit: Option<&str>,
        token: Option<&RepoToken>,
        into: &Path,
    ) -> Result<Fetched, SourceError> {
        for (_, source) in &self.0 {
            match source.fetch(repo, branch, commit, token, into) {
                Err(SourceError::NotFound(_)) => {}
                fetched => return fetched,
            }
        }
        Err(SourceError::NotFound(format!("{repo} at {}", commit.unwrap_or(branch))))
    }
}

/// The file an app writes each `x-weft-caller` it is told into, one line a request (`-` for none), in its build.
pub(super) const TOLD: &str = "told.txt";

/// The file an app writes the key it was given to check that header with (`WEFT_IDENTITY_KEY`), as it starts.
pub(super) const KEY: &str = "key.json";

/// While this file is in its build, an app that starts holds its port and does not listen, and writes its process id and
/// that port there (`4711 23193`), one start a line. Were the port free, another scenario's app could listen on it, and
/// the agent would start this one again on another (`specs/tla/AppPorts.tla`).
pub(super) const DEAF: &str = "deaf";

/// An app on `$PORT` that answers every GET with which of `name`'s deployments it is and who called it, read from the
/// `x-weft-caller` the router signed (decision 0167): `api's production, called by web's production`.
pub(super) fn calling_app(name: &str) -> Vec<(String, String)> {
    let server = format!(
        r#"import base64, http.server, json, os, time

NAME = "{name}"

def side(environment, branch):
    return NAME + "'s production" if environment == "production" else NAME + "'s preview of " + branch

def caller(token):
    if not token:
        return "nobody"
    payload = token.split(".")[1]
    claims = json.loads(base64.urlsafe_b64decode(payload + "=" * (-len(payload) % 4)))
    name = claims["project"] + "'s " + claims["environment"]
    return name + " of " + claims["branch"] if claims.get("branch") else name

with open("{KEY}", "w") as key:
    key.write(os.environ.get("WEFT_IDENTITY_KEY", ""))

class Handler(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        token = self.headers.get("x-weft-caller")
        with open("{TOLD}", "a") as told:
            told.write((token or "-") + "\n")
        me = side(os.environ.get("VERCEL_ENV", "production"), os.environ.get("VERCEL_GIT_COMMIT_REF", ""))
        body = (me + ", called by " + caller(token)).encode()
        self.send_response(200)
        self.send_header("Content-Type", "text/plain")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def log_message(self, *args):
        pass

deaf = os.path.exists("{DEAF}")
at = ("127.0.0.1", int(os.environ["PORT"]))
server = http.server.ThreadingHTTPServer(at, Handler, bind_and_activate=False)
# Kept from listening it holds its port all the same: without SO_REUSEADDR nobody is let in beside it.
server.allow_reuse_address = not deaf
server.server_bind()
if deaf:
    with open("{DEAF}", "a") as starts:
        starts.write(str(os.getpid()) + " " + os.environ["PORT"] + "\n")
while os.path.exists("{DEAF}"):
    time.sleep(0.02)
server.server_activate()
server.serve_forever()
"#
    );
    vec![("Procfile".to_owned(), "web: python3 server.py\n".to_owned()), ("server.py".to_owned(), server)]
}

#[cfg(test)]
#[path = "networked_tests.rs"]
mod tests;
