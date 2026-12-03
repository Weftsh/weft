//! Calls to the control plane's agent API (`weft_contracts::AGENT_ROUTES`).

use serde::Serialize;
use serde::de::DeserializeOwned;
use weft_contracts::{
    AgentHello, AgentLogLine, ApiError, AssignedJob, Claimed, ErrorCode, LogBatch, MissingBuild, Report,
    RoutingTable,
};

pub(crate) struct Client {
    base: String,
    token: String,
    server: String,
    /// What it tells the control plane its server has, for placement.
    memory_mb: Option<u64>,
    /// The id of its data folder (`missing`).
    folder: Option<String>,
    agent: ureq::Agent,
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
        memory_mb: Option<u64>,
        folder: Option<String>,
    ) -> Self {
        let agent = ureq::Agent::config_builder().http_status_as_error(false).build().into();
        let (base, token, server) = (base.to_owned(), token.to_owned(), server.to_owned());
        Self { base, token, server, memory_mb, folder, agent }
    }

    /// Who is calling, with the memory placement weighs (decision 0024).
    fn hello(&self) -> AgentHello {
        AgentHello {
            server: self.server.clone(),
            version: Some(env!("CARGO_PKG_VERSION").to_owned()),
            memory_mb: self.memory_mb,
            folder: self.folder.clone(),
            missing: Vec::new(),
            wait_seconds: None,
            routes: None,
        }
    }

    /// The next job for this server, telling the control plane which routed revisions it has no build for.
    pub(crate) fn claim(&self, missing: Vec<MissingBuild>) -> Result<Option<AssignedJob>, ApiError> {
        let claimed: Claimed = self.post("/v1/agent/claim", &AgentHello { missing, ..self.hello() })?;
        Ok(claimed.job)
    }

    pub(crate) fn renew(&self, job: &str) -> Result<(), ApiError> {
        let _: serde_json::Value = self.post(&format!("/v1/agent/jobs/{job}/renew"), &self.hello())?;
        Ok(())
    }

    pub(crate) fn report(
        &self,
        job: &str,
        outcome: &Result<(), String>,
        warnings: Vec<String>,
        commit: Option<String>,
    ) -> Result<(), ApiError> {
        let report = Report {
            server: self.server.clone(),
            succeeded: outcome.is_ok(),
            detail: outcome.clone().err(),
            warnings,
            commit,
        };
        let _: serde_json::Value = self.post(&format!("/v1/agent/jobs/{job}/report"), &report)?;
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

    pub(crate) fn routes(&self) -> Result<RoutingTable, ApiError> {
        // Server ids are `srv_` and letters and digits: nothing in one needs escaping in a query.
        let url = format!("{}/v1/agent/routes?server={}", self.base, self.server);
        self.read(self.agent.get(&url).header("Authorization", &self.bearer()).call())
    }

    fn bearer(&self) -> String {
        format!("Bearer {}", self.token)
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

/// The server's memory from `/proc/meminfo`, in megabytes; `None` where there is none (a laptop that is not
/// Linux), and the control plane then takes the server to have room.
pub(crate) fn memory_on_this_server() -> Option<u64> {
    let info = std::fs::read_to_string("/proc/meminfo").ok()?;
    let line = info.lines().find(|line| line.starts_with("MemTotal:"))?;
    let kilobytes: u64 = line.split_whitespace().nth(1)?.parse().ok()?;
    Some(kilobytes / 1024)
}
