//! Calls to the control plane's agent API (`weft_contracts::AGENT_ROUTES`).

use serde::Serialize;
use serde::de::DeserializeOwned;
use weft_contracts::{
    AgentHello, AgentStorage, ApiError, Batch, Claimed, Deliveries, DeliveryClaim, DeliveryReport, ErrorCode,
    MissingBuild, Report, RoutingTable, WentBack,
};
use weft_domain::{SaidTls, ServerTls};
use weft_ports::{MOST_REFUSAL, text_at_most};

use crate::folder::read_at_most;

#[derive(Clone)]
pub(crate) struct Client {
    base: String,
    /// The server's key, shared by every clone, so a key one call is handed serves the next (decision 0176).
    key: std::sync::Arc<crate::server_key::ServerKey>,
    /// The server's call key, which signs every call (decision 0181), and the control plane's clock as it last said.
    signing: std::sync::Arc<crate::call_signing::CallSigning>,
    server: String,
    /// What it tells the control plane its server has, for placement.
    memory_mb: Option<u64>,
    /// What it tells the control plane its server's processors are, for the autoscaler (decision 0093).
    cpus: Option<u32>,
    /// Where it tells the control plane its server is reached, for DNS.
    address: Option<std::net::IpAddr>,
    /// Its data folder, where the router beside it writes its load report (decision 0086).
    data_dir: std::path::PathBuf,
    /// When it started, in milliseconds since the Unix epoch: a router started with it has 15 s from then.
    started_ms: u64,
    /// The id of its data folder (`missing`).
    folder: Option<String>,
    /// Whether it can take a release itself (decision 0069).
    updates_itself: bool,
    /// Whether it runs apps as plain processes, so no private network reaches them (decision 0167).
    plain_processes: bool,
    runs_services: Option<std::sync::Arc<crate::services::CanRun>>,
    /// The public half of its router's key, which the team's other routers pin (decision 0167).
    router_key: Option<String>,
    /// Whether the team's bucket answers this server, which every call says (decision 0169).
    bucket: std::sync::Arc<crate::bucket_watch::BucketWatch>,
    reach: roots::Reach,
    /// Whom the calls to the team's bucket take its certificate from (`shelf::trust`).
    bucket_trust: weft_reach::Trust,
}

/// What a job's report says besides its outcome.
#[derive(Debug, Clone, Default)]
pub(crate) struct Ending {
    pub(crate) warnings: Vec<String>,
    /// The commit a build built.
    pub(crate) commit: Option<String>,
    /// The commit's whole message, once the server had the code (decision 0199).
    pub(crate) commit_message: Option<String>,
    /// Why a build was skipped (decision 0068).
    pub(crate) skipped: Option<String>,
    /// What a build runs (decision 0080).
    pub(crate) running: Option<weft_domain::Running>,
    /// A run's exit code (decision 0083).
    pub(crate) exit_code: Option<i32>,
}

impl std::fmt::Debug for Client {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Client")
            .field("base", &self.base)
            .field("server", &self.server)
            .finish_non_exhaustive()
    }
}

impl Client {
    pub(crate) fn new(
        base: &str,
        token: &str,
        server: &str,
        (memory_mb, cpus): (Option<u64>, Option<u32>),
        address: Option<std::net::IpAddr>,
        data_dir: &std::path::Path,
    ) -> Self {
        // A call that outlasts the longest hold by this much is given up on, so a control plane that stopped
        // answering mid-call cannot stall the agent (decision 0043).
        let limit = std::time::Duration::from_secs(weft_contracts::MAX_HOLD_SECONDS + 30);
        let reach = roots::Reach::new(limit);
        let key = std::sync::Arc::new(crate::server_key::ServerKey::at_start(data_dir, token));
        let signing = std::sync::Arc::new(crate::call_signing::CallSigning::at(data_dir));
        let (base, server) = (base.to_owned(), server.to_owned());
        let (folder, data_dir) = (crate::missing::folder_id(data_dir), data_dir.to_owned());
        let router_key = crate::this_server::router_key(&data_dir);
        Self {
            base,
            key,
            signing,
            server,
            memory_mb,
            cpus,
            address,
            data_dir,
            started_ms: now_ms(),
            folder,
            updates_itself: false,
            plain_processes: false,
            runs_services: None,
            router_key,
            bucket: std::sync::Arc::default(),
            reach,
            bucket_trust: weft_reach::Trust::default(),
        }
    }

    /// What every call says of the team's bucket, which each call to it is noted in.
    pub(crate) fn bucket_watch(&self) -> std::sync::Arc<crate::bucket_watch::BucketWatch> {
        std::sync::Arc::clone(&self.bucket)
    }

    /// Says in every call whether this agent can take a release itself.
    pub(crate) fn updates_itself(&mut self, can: bool) {
        self.updates_itself = can;
    }

    /// Says in every call whether this agent runs apps as plain processes, in no network of their own.
    pub(crate) fn plain_processes(&mut self, plain: bool) {
        self.plain_processes = plain;
    }

    /// Who is calling, with the memory placement weighs (decision 0024), and whether its server may hold its team's edge
    /// address and which one its router passes for (0086); that it builds ahead for the team's other servers when labelled
    /// `build` (0094); that it takes a folder's build from the bucket alone (0096); whether it runs apps as plain processes
    /// (0167); whether it can run services now (2051); why the team's bucket does not answer it, while it does not (0169);
    /// and which apps stopped answering after the release it runs (0069).
    pub(crate) fn hello(&self) -> AgentHello {
        AgentHello {
            server: self.server.as_str().into(),
            version: Some(weft_contracts::VERSION.into()),
            memory_mb: self.memory_mb,
            cpus: self.cpus,
            arch: Some(std::env::consts::ARCH.into()),
            address: self.address,
            folder: self.folder.as_deref().map(Into::into),
            missing: Vec::new().into(),
            wait_seconds: None,
            routes: None,
            updates_itself: self.updates_itself,
            router_down: crate::edge::router_down(&self.data_dir, self.started_ms, now_ms()),
            router_version: crate::edge::router_version(&self.data_dir),
            edge_ready: crate::edge::ready(std::path::Path::new(crate::edge::TOOL)),
            edge_address: crate::edge::passes_for(&self.data_dir),
            went_back: None,
            apps_silent: crate::after_release::silent(&self.data_dir, now_ms()),
            moves: Vec::new().into(),
            runs: true,
            builds_ahead: true,
            takes_folders: true,
            takes_memory: true,
            runs_services: self.runs_services.as_ref().is_some_and(|can| can.now()),
            // It runs a production's web processes as a spread, its router sending on to the app's other servers
            // what its own replicas cannot serve yet (decision 0178).
            spreads: true,
            plain_processes: self.plain_processes,
            router_key: self.router_key.clone(),
            bucket_away: self.bucket.away().map(Into::into),
            routes_unread: None,
        }
    }

    /// The next job for this server, telling the control plane which routed revisions it has no build for. With `hold`,
    /// the control plane may keep the call open that long while there is nothing to do and `routes`, the agent's routing
    /// table, is current (decision 0043). `went_back` is the release it last went back from, and why, until a claim has said
    /// so (0069). `moves` says how far this server has got with each move it takes part in (0071).
    pub(crate) fn claim(
        &self,
        missing: Vec<MissingBuild>,
        hold: Option<(u64, String)>,
        went_back: Option<WentBack>,
        moves: Vec<weft_contracts::MoveReport>,
    ) -> Result<Claimed, ApiError> {
        let (wait_seconds, routes) =
            hold.map_or((None, None), |(seconds, etag)| (Some(seconds), Some(etag.into())));
        let (missing, moves) = (missing.into(), moves.into());
        let hello = AgentHello { missing, wait_seconds, routes, went_back, moves, ..self.hello() };
        self.post("/v1/agent/claim", &hello)
    }

    /// A claim for word of a release alone, answered at once, from an agent that could not take its routing table,
    /// for `why`.
    pub(crate) fn claim_unread(&self, why: &str, went_back: Option<WentBack>) -> Result<Claimed, ApiError> {
        let hello = AgentHello { routes_unread: Some(why.into()), went_back, ..self.hello() };
        self.post("/v1/agent/claim", &hello)
    }

    /// Keeps the lease of job `job`, and says how far this server has got with each move, as no claim does while a job
    /// runs.
    pub(crate) fn renew(&self, job: &str, moves: Vec<weft_contracts::MoveReport>) -> Result<(), ApiError> {
        let hello = AgentHello { moves: moves.into(), ..self.hello() };
        let _: serde_json::Value = self.post(&format!("/v1/agent/jobs/{job}/renew"), &hello)?;
        Ok(())
    }

    pub(crate) fn report(
        &self,
        job: &str,
        outcome: &Result<(), String>,
        ending: Ending,
    ) -> Result<(), ApiError> {
        let Ending { warnings, commit, commit_message, skipped, running, exit_code } = ending;
        // A skipped build is not a succeeded one to a control plane that does not know skipping (decision 0068).
        let report = Report {
            server: self.server.as_str().into(),
            succeeded: outcome.is_ok() && skipped.is_none(),
            detail: outcome.as_ref().err().or(skipped.as_ref()).cloned(),
            warnings: warnings.into_iter().map(Into::into).collect::<Vec<_>>().into(),
            commit: commit.map(Into::into),
            commit_message: commit_message.map(Into::into),
            skipped: skipped.map(Into::into),
            running,
            exit_code,
        };
        let _: serde_json::Value = self.post(&format!("/v1/agent/jobs/{job}/report"), &report)?;
        Ok(())
    }

    /// Due background jobs for this server's productions, up to `most`, held up to `hold` seconds while none is
    /// due (decision 0057).
    pub(crate) fn claim_deliveries(&self, most: usize, hold: Option<u64>) -> Result<Deliveries, ApiError> {
        let claim = DeliveryClaim { server: self.server.as_str().into(), most, wait_seconds: hold };
        self.post("/v1/agent/deliveries/claim", &claim)
    }

    /// How attempt `attempt` of job `job` went: the app's status, or why there was none.
    pub(crate) fn report_delivery(
        &self,
        job: &str,
        attempt: u32,
        answer: Result<u16, String>,
    ) -> Result<(), ApiError> {
        let (status, why) = match answer {
            Ok(status) => (Some(status), None),
            Err(why) => (None, Some(why.into())),
        };
        let report = DeliveryReport { server: self.server.as_str().into(), attempt, status, why };
        let _: serde_json::Value = self.post(&format!("/v1/agent/deliveries/{job}/report"), &report)?;
        Ok(())
    }

    /// Sends what apps wrote to this server's disk (decision 0082).
    pub(crate) fn disk(&self, apps: &[weft_contracts::AppDiskWrites]) -> Result<(), ApiError> {
        for apps in Batch::split(apps.iter().cloned()) {
            let report = weft_contracts::DiskReport { server: self.server.as_str().into(), apps };
            let _: serde_json::Value = self.post("/v1/agent/disk", &report)?;
        }
        Ok(())
    }

    /// Says what each app this server serves is doing, and each host's TLS/ACME standing (decisions 0097 and 0210),
    /// whether its router says that it answers challenges sent on, and which stopped projects have nothing left here
    /// (decision 1829).
    pub(crate) fn app_states(
        &self,
        apps: Vec<weft_contracts::ReportedApp>,
        tls: Vec<weft_contracts::TlsHostStatus>,
        answers_sent_on_challenges: bool,
        stopped: Vec<weft_contracts::EndedProject>,
    ) -> Result<(), ApiError> {
        let report = weft_contracts::AppsReport {
            server: self.server.as_str().into(),
            apps: apps.into(),
            tls: ServerTls::held(tls.into_iter().map(SaidTls::from)),
            answers_sent_on_challenges,
            stopped: stopped.into(),
        };
        let _: serde_json::Value = self.post(weft_contracts::APPS_ROUTE.1, &report)?;
        Ok(())
    }

    /// Sends Server Hygiene & Patch Status (decision 0212).
    pub(crate) fn hygiene(&self, hygiene: &weft_contracts::HygienePayload) -> Result<(), ApiError> {
        let report =
            weft_contracts::HygieneReport { server: self.server.as_str().into(), hygiene: hygiene.clone() };
        let _: serde_json::Value = self.post(weft_contracts::HYGIENE_ROUTE.1, &report)?;
        Ok(())
    }

    /// Says how a preview built here answered its smoke test (decision 0084).
    pub(crate) fn smoke_test(&self, report: &weft_contracts::SmokeReport) -> Result<(), ApiError> {
        let _: serde_json::Value = self.post("/v1/agent/smoke-tests", report)?;
        Ok(())
    }

    /// The routing table for this server, and its `ETag` (absent from a control plane that sends none).
    pub(crate) fn routes(&self) -> Result<(RoutingTable, Option<String>), ApiError> {
        // Server ids are `srv_` and letters and digits: nothing in one needs escaping in a query.
        let path = format!("/v1/agent/routes?server={}", self.server);
        let url = format!("{}{path}", self.base);
        let response = self.sent(|agent| self.signed(agent.get(&url), "GET", &path, b"").call());
        let etag = response
            .as_ref()
            .ok()
            .and_then(|r| r.headers().get("etag"))
            .and_then(|value| value.to_str().ok())
            .map(str::to_owned);
        Ok((self.read(response)?, etag))
    }

    /// The team's bucket, if it connected one (decision 0046).
    pub(crate) fn storage(&self) -> Result<AgentStorage, ApiError> {
        let (path, url) = ("/v1/agent/storage", format!("{}/v1/agent/storage", self.base));
        self.read(self.sent(|agent| self.signed(agent.get(&url), "GET", path, b"").call()))
    }

    /// A folder uploaded to deploy that the control plane holds (decision 0096), at `path`: at most `bytes`,
    /// given as long as 100 MB takes on a slow link.
    pub(crate) fn folder(&self, path: &str, bytes: u64) -> Result<Vec<u8>, String> {
        let url = format!("{}{path}", self.base);
        let answer = self.sent(|agent| {
            let request = self.signed(agent.get(&url), "GET", path, b"");
            request.config().timeout_global(Some(crate::folder::FETCH_WITHIN)).build().call()
        });
        let mut answer =
            answer.map_err(|e| format!("cannot reach the control plane at {}: {e}", self.base))?;
        self.heard(answer.headers());
        let status = answer.status().as_u16();
        if !(200..300).contains(&status) {
            let text = text_at_most(answer.body_mut().as_reader(), MOST_REFUSAL).unwrap_or_default();
            let refused = serde_json::from_str::<ApiError>(&text).map(|error| error.message);
            return Err(refused.unwrap_or_else(|_| format!("the control plane answered {status}: {text}")));
        }
        read_at_most(answer.body_mut().as_reader(), bytes)
    }

    /// `request` to `path` (with its query) with `body`, carrying the server's key, signed with its call key.
    fn signed<B>(
        &self,
        request: ureq::RequestBuilder<B>,
        method: &str,
        path: &str,
        body: &[u8],
    ) -> ureq::RequestBuilder<B> {
        let bearer = self.key.bearer();
        let signed = self.signing.headers(method, path, body, &bearer);
        let request = request.header("Authorization", &bearer);
        signed.into_iter().fold(request, |request, (name, value)| request.header(name, value))
    }

    /// Takes what an answer says besides its body: the server's key, when it hands one over, and the time.
    fn heard(&self, headers: &ureq::http::HeaderMap) {
        self.key.heard(headers);
        self.signing.heard(headers);
    }

    fn post<B: Serialize, T: DeserializeOwned>(&self, path: &str, body: &B) -> Result<T, ApiError> {
        let (body, url) = (json(body)?, format!("{}{path}", self.base));
        self.read(
            self.sent(|agent| {
                self.signed(agent.post(&url), "POST", path, &body).content_type(JSON).send(&body)
            }),
        )
    }
}

/// What a JSON body is sent as.
const JSON: &str = "application/json";

/// `body` as JSON, as its signature covers it.
fn json<B: Serialize>(body: &B) -> Result<Vec<u8>, ApiError> {
    serde_json::to_vec(body).map_err(|e| ApiError::new(ErrorCode::Internal, e.to_string()))
}

/// The wall clock, in milliseconds since the Unix epoch.
fn now_ms() -> u64 {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
    u64::try_from(now.as_millis()).unwrap_or(u64::MAX)
}

#[path = "client_again.rs"]
mod again;

#[path = "client_answers.rs"]
mod answers;

#[path = "client_challenges.rs"]
mod challenges;
#[path = "client_seals.rs"]
mod seals;
#[path = "client_weft_lines.rs"]
mod weft_lines;

#[path = "client_dated.rs"]
mod dated;

#[path = "client_gone_builds.rs"]
mod gone_builds;
#[path = "client_roots.rs"]
mod roots;
#[path = "client_services.rs"]
mod services;

#[cfg(test)]
#[path = "client_tests.rs"]
mod tests;
