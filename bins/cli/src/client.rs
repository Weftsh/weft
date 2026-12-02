//! Talking to the control plane. Every failure comes back as an `ApiError`, so the exit code follows its code.

use serde::Serialize;
use serde::de::DeserializeOwned;
use weft_contracts::{ApiError, ErrorCode};

pub(crate) struct Client {
    base: String,
    token: String,
    agent: ureq::Agent,
}

impl std::fmt::Debug for Client {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Client").field("base", &self.base).finish_non_exhaustive()
    }
}

impl Client {
    pub(crate) fn new(base: &str, token: &str) -> Self {
        let agent = ureq::Agent::config_builder().http_status_as_error(false).build().into();
        Self { base: base.trim_end_matches('/').to_owned(), token: token.to_owned(), agent }
    }

    pub(crate) fn get<T: DeserializeOwned>(&self, path: &str) -> Result<T, ApiError> {
        let response = self.agent.get(&self.url(path)).header("Authorization", &self.bearer()).call();
        self.read(response)
    }

    pub(crate) fn post<B: Serialize, T: DeserializeOwned>(
        &self,
        path: &str,
        body: &B,
    ) -> Result<T, ApiError> {
        let response =
            self.agent.post(&self.url(path)).header("Authorization", &self.bearer()).send_json(body);
        self.read(response)
    }

    fn url(&self, path: &str) -> String {
        format!("{}{path}", self.base)
    }

    fn bearer(&self) -> String {
        format!("Bearer {}", self.token)
    }

    fn read<T: DeserializeOwned>(
        &self,
        response: Result<ureq::http::Response<ureq::Body>, ureq::Error>,
    ) -> Result<T, ApiError> {
        let mut response = response.map_err(|error| {
            ApiError::new(
                ErrorCode::Unavailable,
                format!("cannot reach the control plane at {}: {error}", self.base),
            )
        })?;
        let status = response.status().as_u16();
        let text = response.body_mut().read_to_string().map_err(|error| {
            ApiError::new(ErrorCode::Unavailable, format!("the response was cut off: {error}"))
        })?;
        if (200..300).contains(&status) {
            return serde_json::from_str(&text).map_err(|error| {
                ApiError::new(
                    ErrorCode::Internal,
                    format!("the control plane sent something unexpected: {error}"),
                )
            });
        }
        Err(serde_json::from_str(&text).unwrap_or_else(|_| {
            ApiError::new(
                ErrorCode::Internal,
                format!("the control plane answered {status}: {}", text.trim()),
            )
        }))
    }
}

/// Escapes a path segment, so a name with `/` or `?` cannot reach a different route.
pub(crate) fn segment(value: &str) -> String {
    value
        .bytes()
        .map(|b| {
            if b.is_ascii_alphanumeric() || b == b'-' || b == b'_' {
                char::from(b).to_string()
            } else {
                format!("%{b:02X}")
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escapes_anything_that_could_change_the_route() {
        assert_eq!(segment("shop"), "shop");
        assert_eq!(segment("../a?b"), "%2E%2E%2Fa%3Fb");
    }

    #[test]
    fn reports_an_unreachable_control_plane_as_unavailable() {
        let client = Client::new("http://127.0.0.1:1", "t");
        let error = client.get::<serde_json::Value>("/v1/projects").unwrap_err();
        assert_eq!(error.code, ErrorCode::Unavailable);
        assert!(
            error.message.starts_with("cannot reach the control plane at http://127.0.0.1:1"),
            "{}",
            error.message
        );
    }
}
