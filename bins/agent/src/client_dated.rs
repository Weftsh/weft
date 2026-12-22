//! What is sent with when it happened, by this server's clock: each app's minutes and the lines of its log, each dated
//! by the control plane's (`CallSigning::dated`), which keeps no minute it has yet to reach.

use weft_contracts::{AgentMinute, ApiError, Batch, LogBatch, MetricBatch, SentLine};

use super::Client;

impl Client {
    /// Sends log lines, at most a thousand a call (what the control plane takes at once).
    pub(crate) fn logs(&self, lines: impl Iterator<Item = SentLine>) -> Result<(), ApiError> {
        for lines in Batch::split(lines.map(|line| SentLine { at: self.signing.dated(line.at), ..line })) {
            let batch = LogBatch { server: self.server.as_str().into(), lines };
            let _: serde_json::Value = self.post("/v1/agent/logs", &batch)?;
        }
        Ok(())
    }

    /// Sends each app's minutes, at most a thousand a call (what the control plane takes at once).
    pub(crate) fn metrics(&self, minutes: &[AgentMinute]) -> Result<(), ApiError> {
        let dated =
            |sent: &AgentMinute| AgentMinute { minute: self.signing.dated(sent.minute), ..sent.clone() };
        for minutes in Batch::split(minutes.iter().map(dated)) {
            let batch = MetricBatch { server: self.server.as_str().into(), minutes };
            let _: serde_json::Value = self.post("/v1/agent/metrics", &batch)?;
        }
        Ok(())
    }
}
