//! The DNS-01 values the router beside the agent proves the previews wildcard with (decision 0101), published and
//! taken back by the control plane.

use weft_contracts::{ApiError, ErrorCode};
use weft_ports::{MOST_REFUSAL, text_at_most};

use super::{Client, JSON, json};

impl Client {
    /// Has the control plane publish a DNS-01 value the router beside it proves the previews wildcard with
    /// (decision 0101); returns once it is published.
    pub(crate) fn publish_challenge(&self, name: &str, value: &str) -> Result<(), ApiError> {
        let path = weft_contracts::challenges::KEEP_ROUTE.1;
        let body = json(&self.challenge(name, value))?;
        let url = format!("{}{path}", self.base);
        let answer = self
            .sent(|| self.signed(self.agent.put(&url), "PUT", path, &body).content_type(JSON).send(&body));
        let _: weft_contracts::challenges::ChallengeKept = self.read(answer)?;
        Ok(())
    }

    /// Has the control plane take a DNS-01 value back out.
    pub(crate) fn take_back_challenge(&self, name: &str, value: &str) -> Result<(), ApiError> {
        let path = weft_contracts::challenges::TAKE_BACK_ROUTE.1;
        let body = json(&self.challenge(name, value))?;
        let url = format!("{}{path}", self.base);
        let answer = self.sent(|| {
            let request = self.agent.delete(&url).force_send_body();
            self.signed(request, "DELETE", path, &body).content_type(JSON).send(&body)
        });
        let mut response = answer.map_err(|e| {
            ApiError::new(
                ErrorCode::Unavailable,
                format!("cannot reach the control plane at {}: {e}", self.base),
            )
        })?;
        self.heard(response.headers());
        let status = response.status().as_u16();
        if (200..300).contains(&status) {
            return Ok(());
        }
        let text = text_at_most(response.body_mut().as_reader(), MOST_REFUSAL).unwrap_or_default();
        Err(serde_json::from_str(&text)
            .unwrap_or_else(|_| ApiError::new(ErrorCode::Internal, format!("{status}: {text}"))))
    }

    fn challenge(&self, name: &str, value: &str) -> weft_contracts::challenges::ChallengeValue {
        let (server, name, value) = (self.server.clone(), name.to_owned(), value.to_owned());
        weft_contracts::challenges::ChallengeValue { server, name, value }
    }
}
