//! Calls to the control plane's agent API (`weft_contracts::AGENT_ROUTES`).

use serde::Serialize;
use serde::de::DeserializeOwned;
use weft_contracts::{
    AgentHello, AgentLogLine, AgentMinute, AgentStorage, ApiError, Claimed, Deliveries, DeliveryClaim,
    DeliveryReport, ErrorCode, LogBatch, MetricBatch, MissingBuild, Report, RoutingTable, WentBack,
};

#[derive(Clone)]
pub(crate) struct Client {
    base: String,
    /// The server's key, shared by every clone, so a key one call is handed serves the next (decision 0176).
    key: std::sync::Arc<crate::server_key::ServerKey>,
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
    /// The public half of its router's key, which the team's other routers pin (decision 0167).
    router_key: Option<String>,
    /// Whether the team's bucket answers this server, which every call says (decision 0169).
    bucket: std::sync::Arc<crate::bucket_watch::BucketWatch>,
    agent: ureq::Agent,
}

/// What a job's report says besides its outcome.
#[derive(Debug, Default)]
pub(crate) struct Ending {
    pub(crate) warnings: Vec<String>,
    /// The commit a build built.
    pub(crate) commit: Option<String>,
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
        let agent = ureq::Agent::config_builder()
            .http_status_as_error(false)
            .timeout_global(Some(limit))
            .build()
            .into();
        let key = std::sync::Arc::new(crate::server_key::ServerKey::at_start(data_dir, token));
        let (base, server) = (base.to_owned(), server.to_owned());
        let (folder, data_dir) = (crate::missing::folder_id(data_dir), data_dir.to_owned());
        let router_key = crate::this_server::router_key(&data_dir);
        let started_ms = now_ms();
        Self {
            base,
            key,
            server,
            memory_mb,
            cpus,
            address,
            data_dir,
            started_ms,
            folder,
            updates_itself: false,
            plain_processes: false,
            router_key,
            bucket: std::sync::Arc::default(),
            agent,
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

    /// Who is calling, with the memory placement weighs (decision 0024), and whether its server may hold its team's
    /// edge address (decision 0086); that it builds ahead for the team's other servers when labelled `build`
    /// (decision 0094); whether it runs apps as plain processes (decision 0167); and why the team's bucket does not
    /// answer it, while it does not (decision 0169).
    fn hello(&self) -> AgentHello {
        AgentHello {
            server: self.server.clone(),
            version: Some(weft_contracts::VERSION.to_owned()),
            memory_mb: self.memory_mb,
            cpus: self.cpus,
            address: self.address,
            folder: self.folder.clone(),
            missing: Vec::new(),
            wait_seconds: None,
            routes: None,
            updates_itself: self.updates_itself,
            router_down: crate::edge::router_down(&self.data_dir, self.started_ms, now_ms()),
            edge_ready: crate::edge::ready(std::path::Path::new(crate::edge::TOOL)),
            went_back: None,
            moves: Vec::new(),
            runs: true,
            builds_ahead: true,
            // It runs a production's web processes as a spread, its router sending on to the app's other servers
            // what its own replicas cannot serve yet (decision 0178).
            spreads: true,
            plain_processes: self.plain_processes,
            router_key: self.router_key.clone(),
            bucket_away: self.bucket.away(),
        }
    }

    /// The next job for this server, telling the control plane which routed revisions it has no build for. With
    /// `hold`, the control plane may keep the call open that long while there is nothing to do and `routes`, the
    /// agent's routing table, is current (decision 0043).
    /// `went_back` is the release it last went back from, and why, until a claim has said so (decision 0069).
    /// `moves` says how far this server has got with each move it takes part in (decision 0071).
    pub(crate) fn claim(
        &self,
        missing: Vec<MissingBuild>,
        hold: Option<(u64, String)>,
        went_back: Option<WentBack>,
        moves: Vec<weft_contracts::MoveReport>,
    ) -> Result<Claimed, ApiError> {
        let (wait_seconds, routes) = hold.map_or((None, None), |(seconds, etag)| (Some(seconds), Some(etag)));
        let hello = AgentHello { missing, wait_seconds, routes, went_back, moves, ..self.hello() };
        self.post("/v1/agent/claim", &hello)
    }

    pub(crate) fn renew(&self, job: &str) -> Result<(), ApiError> {
        let _: serde_json::Value = self.post(&format!("/v1/agent/jobs/{job}/renew"), &self.hello())?;
        Ok(())
    }

    pub(crate) fn report(
        &self,
        job: &str,
        outcome: &Result<(), String>,
        ending: Ending,
    ) -> Result<(), ApiError> {
        let Ending { warnings, commit, skipped, running, exit_code } = ending;
        // A skipped build is not a succeeded one to a control plane that does not know skipping (decision 0068).
        let report = Report {
            server: self.server.clone(),
            succeeded: outcome.is_ok() && skipped.is_none(),
            detail: outcome.clone().err().or_else(|| skipped.clone()),
            warnings,
            commit,
            skipped,
            running,
            exit_code,
        };
        let _: serde_json::Value = self.post(&format!("/v1/agent/jobs/{job}/report"), &report)?;
        Ok(())
    }

    /// Due background jobs for this server's productions, up to `most`, held up to `hold` seconds while none is
    /// due (decision 0057).
    pub(crate) fn claim_deliveries(&self, most: usize, hold: Option<u64>) -> Result<Deliveries, ApiError> {
        let claim = DeliveryClaim { server: self.server.clone(), most, wait_seconds: hold };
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
            Err(why) => (None, Some(why)),
        };
        let report = DeliveryReport { server: self.server.clone(), attempt, status, why };
        let _: serde_json::Value = self.post(&format!("/v1/agent/deliveries/{job}/report"), &report)?;
        Ok(())
    }

    /// Sends log lines, at most a thousand a call (what the control plane takes at once).
    pub(crate) fn logs(&self, lines: &[AgentLogLine]) -> Result<(), ApiError> {
        for chunk in lines.chunks(1_000) {
            let batch = LogBatch { server: self.server.clone(), lines: chunk.to_vec() };
            let _: serde_json::Value = self.post("/v1/agent/logs", &batch)?;
        }
        Ok(())
    }

    /// Sends each app's minutes, at most a thousand a call (what the control plane takes at once).
    pub(crate) fn metrics(&self, minutes: &[AgentMinute]) -> Result<(), ApiError> {
        for chunk in minutes.chunks(1_000) {
            let batch = MetricBatch { server: self.server.clone(), minutes: chunk.to_vec() };
            let _: serde_json::Value = self.post("/v1/agent/metrics", &batch)?;
        }
        Ok(())
    }

    /// Sends what apps wrote to this server's disk (decision 0082).
    pub(crate) fn disk(&self, apps: &[weft_contracts::AppDiskWrites]) -> Result<(), ApiError> {
        for chunk in apps.chunks(1_000) {
            let report = weft_contracts::DiskReport { server: self.server.clone(), apps: chunk.to_vec() };
            let _: serde_json::Value = self.post("/v1/agent/disk", &report)?;
        }
        Ok(())
    }

    /// Says what each app this server serves is doing (decision 0097).
    pub(crate) fn app_states(&self, apps: &[weft_contracts::ReportedApp]) -> Result<(), ApiError> {
        let report = weft_contracts::AppsReport { server: self.server.clone(), apps: apps.to_vec() };
        let _: serde_json::Value = self.post(weft_contracts::APPS_ROUTE.1, &report)?;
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
        let url = format!("{}/v1/agent/routes?server={}", self.base, self.server);
        let response = self.agent.get(&url).header("Authorization", &self.bearer()).call();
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
        let url = format!("{}/v1/agent/storage", self.base);
        self.read(self.agent.get(&url).header("Authorization", &self.bearer()).call())
    }

    /// A folder uploaded to deploy that the control plane holds (decision 0096), at `path`: at most `bytes` and one
    /// more, given as long as 100 MB takes on a slow link.
    pub(crate) fn folder(&self, path: &str, bytes: u64) -> Result<Vec<u8>, String> {
        let url = format!("{}{path}", self.base);
        let request = self.agent.get(&url).header("Authorization", &self.bearer());
        let answer = request.config().timeout_global(Some(crate::folder::FETCH_WITHIN)).build().call();
        let mut answer =
            answer.map_err(|e| format!("cannot reach the control plane at {}: {e}", self.base))?;
        self.key.heard(answer.headers());
        let status = answer.status().as_u16();
        if !(200..300).contains(&status) {
            let text = answer.body_mut().read_to_string().unwrap_or_default();
            let refused = serde_json::from_str::<ApiError>(&text).map(|error| error.message);
            return Err(refused.unwrap_or_else(|_| format!("the control plane answered {status}: {text}")));
        }
        crate::folder::read_at_most(answer.body_mut().as_reader(), bytes)
    }

    fn bearer(&self) -> String {
        self.key.bearer()
    }

    /// Has the control plane publish a DNS-01 value the router beside it proves the previews wildcard with
    /// (decision 0101); returns once it is published.
    pub(crate) fn publish_challenge(&self, name: &str, value: &str) -> Result<(), ApiError> {
        let url = format!("{}{}", self.base, weft_contracts::challenges::KEEP_ROUTE.1);
        let put = self
            .agent
            .put(&url)
            .header("Authorization", &self.bearer())
            .send_json(self.challenge(name, value));
        let _: weft_contracts::challenges::ChallengeKept = self.read(put)?;
        Ok(())
    }

    /// Has the control plane take a DNS-01 value back out.
    pub(crate) fn take_back_challenge(&self, name: &str, value: &str) -> Result<(), ApiError> {
        let url = format!("{}{}", self.base, weft_contracts::challenges::TAKE_BACK_ROUTE.1);
        let request = self.agent.delete(&url).header("Authorization", &self.bearer()).force_send_body();
        let mut response = request.send_json(self.challenge(name, value)).map_err(|e| {
            ApiError::new(
                ErrorCode::Unavailable,
                format!("cannot reach the control plane at {}: {e}", self.base),
            )
        })?;
        self.key.heard(response.headers());
        let status = response.status().as_u16();
        if (200..300).contains(&status) {
            return Ok(());
        }
        let text = response.body_mut().read_to_string().unwrap_or_default();
        Err(serde_json::from_str(&text)
            .unwrap_or_else(|_| ApiError::new(ErrorCode::Internal, format!("{status}: {text}"))))
    }

    fn challenge(&self, name: &str, value: &str) -> weft_contracts::challenges::ChallengeValue {
        let (server, name, value) = (self.server.clone(), name.to_owned(), value.to_owned());
        weft_contracts::challenges::ChallengeValue { server, name, value }
    }

    fn post<B: Serialize, T: DeserializeOwned>(&self, path: &str, body: &B) -> Result<T, ApiError> {
        let url = format!("{}{path}", self.base);
        self.read(self.agent.post(&url).header("Authorization", &self.bearer()).send_json(body))
    }

    fn read<T: DeserializeOwned>(
        &self,
        response: Result<ureq::http::Response<ureq::Body>, ureq::Error>,
    ) -> Result<T, ApiError> {
        let mut response = response.map_err(|e| {
            ApiError::new(
                ErrorCode::Unavailable,
                format!("cannot reach the control plane at {}: {e}", self.base),
            )
        })?;
        self.key.heard(response.headers());
        let status = response.status().as_u16();
        let text = response
            .body_mut()
            .read_to_string()
            .map_err(|e| ApiError::new(ErrorCode::Unavailable, e.to_string()))?;
        if (200..300).contains(&status) {
            return serde_json::from_str(&text)
                .map_err(|e| ApiError::new(ErrorCode::Internal, e.to_string()));
        }
        Err(serde_json::from_str(&text)
            .unwrap_or_else(|_| ApiError::new(ErrorCode::Internal, format!("{status}: {text}"))))
    }
}

/// The wall clock, in milliseconds since the Unix epoch.
fn now_ms() -> u64 {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
    u64::try_from(now.as_millis()).unwrap_or(u64::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn says_its_routers_key_made_once_in_its_data_folder() {
        let dir = weft_testkit::TempDir::new("agent-router-key");
        let client = Client::new("http://127.0.0.1:1", "token", "srv_1", (None, None), None, dir.path());
        let said = client.hello().router_key.unwrap();
        assert!(said.starts_with("ed25519:") && said.len() == 8 + 64, "{said}");
        assert!(dir.path().join(weft_contracts::ROUTER_KEY_FILE).exists());
        let again = Client::new("http://127.0.0.1:1", "token", "srv_1", (None, None), None, dir.path());
        assert_eq!(again.hello().router_key, Some(said), "the same key after a restart");
    }

    #[test]
    fn says_no_key_where_it_cannot_keep_one() {
        let dir = weft_testkit::TempDir::new("agent-router-key-none");
        let not_a_folder = dir.path().join("file");
        std::fs::write(&not_a_folder, "").unwrap();
        let client = Client::new("http://127.0.0.1:1", "token", "srv_1", (None, None), None, &not_a_folder);
        assert_eq!(client.hello().router_key, None);
    }
}
