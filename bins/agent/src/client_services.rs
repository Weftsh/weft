//! What this server is to run of its team's services, and what it says of them (decision 2051).

use weft_contracts::{AgentServices, ApiError, ErrorCode, ReportedService, ServicesReport};

use super::Client;
use crate::services::CanRun;

impl Client {
    /// Says in every call whether this server can run services, as `can` finds it then.
    pub(crate) fn runs_services(&mut self, can: CanRun) {
        self.runs_services = Some(std::sync::Arc::new(can));
    }

    /// The services this server is to run, with their passwords, and those it is to remove.
    pub(crate) fn services(&self) -> Result<AgentServices, ApiError> {
        // Nothing in a server's id needs escaping in a query (`routes`).
        let path = format!("/v1/agent/services?server={}", self.server);
        let url = format!("{}{path}", self.base);
        let answer = self.sent(|agent| self.signed(agent.get(&url), "GET", &path, b"").call());
        self.read(answer).map_err(|error| match error.code {
            // The parser's own words quote the answer, which holds passwords.
            ErrorCode::Internal => ApiError::new(error.code, "this agent cannot read the answer"),
            _ => error,
        })
    }

    /// Says how each of `services` stands.
    pub(crate) fn say_services(&self, services: Vec<ReportedService>) -> Result<(), ApiError> {
        let report = ServicesReport { server: self.server.as_str().into(), services: services.into() };
        let _: serde_json::Value = self.post("/v1/agent/services", &report)?;
        Ok(())
    }
}
