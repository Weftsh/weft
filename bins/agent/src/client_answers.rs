//! What the control plane answers, read whole within a limit and as JSON.

use serde::de::DeserializeOwned;
use weft_contracts::{ApiError, ErrorCode};
use weft_ports::{Unread, text_at_most};

use super::Client;

/// The most of one answer that is read. The largest is a team's routing table, which grows with its projects. Past it the
/// answer is refused by name, and the agent goes on by its last table (`turn`).
const LARGEST: u64 = 64 << 20;

impl Client {
    pub(super) fn read<T: DeserializeOwned>(&self, response: super::again::Answer) -> Result<T, ApiError> {
        let mut response = response.map_err(|e| {
            ApiError::new(
                ErrorCode::Unavailable,
                format!("cannot reach the control plane at {}: {e}", self.base),
            )
        })?;
        self.heard(response.headers());
        let status = response.status().as_u16();
        let text = text_at_most(response.body_mut().as_reader(), LARGEST).map_err(|unread| match unread {
            Unread::TooLong(most) => ApiError::new(
                ErrorCode::Internal,
                format!("the control plane's answer is over the {} MB this agent reads", most >> 20),
            ),
            Unread::BrokenOff(_) => ApiError::new(ErrorCode::Unavailable, unread.to_string()),
        })?;
        if (200..300).contains(&status) {
            return serde_json::from_str(&text)
                .map_err(|e| ApiError::new(ErrorCode::Internal, e.to_string()));
        }
        Err(serde_json::from_str(&text).unwrap_or_else(|_| {
            let said: String = text.chars().take(500).collect();
            ApiError::new(ErrorCode::Internal, format!("{status}: {said}"))
        }))
    }
}
