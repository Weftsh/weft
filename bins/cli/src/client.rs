//! Talking to the control plane. Every failure comes back as an `ApiError`, so the exit code follows its code.

use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Map, Value};
use weft_contracts::{ApiError, ErrorCode, IDEMPOTENCY_KEY_HEADER, Method, Operation};
use weft_ports::{MOST_ANSWER, text_at_most};

/// How long one call may take, a folder's archive sent whole on a slow link among them: a control plane that stops
/// answering ends the command rather than holding a script for good.
const CALL_WITHIN: std::time::Duration = std::time::Duration::from_secs(30 * 60);

pub(crate) struct Client {
    base: String,
    token: String,
    agent: ureq::Agent,
    /// Sent with every write, so the same command run again with the same key happens once (decision 0031).
    idempotency_key: Option<String>,
}

impl std::fmt::Debug for Client {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Client").field("base", &self.base).finish_non_exhaustive()
    }
}

impl Client {
    pub(crate) fn new(base: &str, token: &str) -> Self {
        let agent = ureq::Agent::config_builder()
            .http_status_as_error(false)
            .timeout_global(Some(CALL_WITHIN))
            .build()
            .into();
        Self {
            base: base.trim_end_matches('/').to_owned(),
            token: token.to_owned(),
            agent,
            idempotency_key: None,
        }
    }

    /// The same client, sending `key` with every write.
    pub(crate) fn with_idempotency_key(mut self, key: Option<String>) -> Self {
        self.idempotency_key = key;
        self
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
        self.send(Method::Post, path, body, self.idempotency_key.as_deref())
    }

    /// A `POST` that never carries the idempotency key: a step of a command whose key is another request's.
    pub(crate) fn post_without_key<B: Serialize, T: DeserializeOwned>(
        &self,
        path: &str,
        body: &B,
    ) -> Result<T, ApiError> {
        self.send(Method::Post, path, body, None)
    }

    /// A `POST` with no token, from someone who has none yet.
    pub(crate) fn post_signed_out<B: Serialize, T: DeserializeOwned>(
        &self,
        path: &str,
        body: &B,
    ) -> Result<T, ApiError> {
        self.read(self.agent.post(&self.url(path)).send_json(body))
    }

    /// A `PUT` of `archive` whole, a folder's (decision 0096), with no idempotency key: the control plane takes one
    /// archive once whatever is sent again.
    pub(crate) fn put_archive<T: DeserializeOwned>(&self, path: &str, archive: &[u8]) -> Result<T, ApiError> {
        let request = self.agent.put(&self.url(path)).header("Authorization", &self.bearer());
        self.read(request.header("Content-Type", "application/gzip").send(archive))
    }

    pub(crate) fn put<B: Serialize, T: DeserializeOwned>(&self, path: &str, body: &B) -> Result<T, ApiError> {
        self.send(Method::Put, path, body, self.idempotency_key.as_deref())
    }

    pub(crate) fn delete<T: DeserializeOwned>(&self, path: &str) -> Result<T, ApiError> {
        self.remove(path, self.idempotency_key.as_deref())
    }

    /// A `POST` or `PUT` with a JSON body, and the idempotency key when there is one.
    fn send<B: Serialize, T: DeserializeOwned>(
        &self,
        method: Method,
        path: &str,
        body: &B,
        key: Option<&str>,
    ) -> Result<T, ApiError> {
        let url = self.url(path);
        let request = if method == Method::Put { self.agent.put(&url) } else { self.agent.post(&url) };
        let request = request.header("Authorization", &self.bearer());
        let response = match key {
            Some(key) => request.header(IDEMPOTENCY_KEY_HEADER, key).send_json(body),
            None => request.send_json(body),
        };
        self.read(response)
    }

    /// A `DELETE`, and the idempotency key when there is one.
    fn remove<T: DeserializeOwned>(&self, path: &str, key: Option<&str>) -> Result<T, ApiError> {
        let request = self.agent.delete(&self.url(path)).header("Authorization", &self.bearer());
        let response = match key {
            Some(key) => request.header(IDEMPOTENCY_KEY_HEADER, key).call(),
            None => request.call(),
        };
        self.read(response)
    }

    /// Performs `op` with `inputs`: those named in its path fill it, the rest are its JSON body.
    pub(crate) fn operation(&self, op: &Operation, inputs: &Map<String, Value>) -> Result<Value, ApiError> {
        let asked = weft_contracts::mcp::request_of(op, inputs);
        // The key travels as a header, never in the path or the body: the tool's own, or the command's.
        let key = asked.idempotency_key.as_deref().or(self.idempotency_key.as_deref());
        match (asked.method, asked.body) {
            (Method::Get, _) => self.get(&asked.path),
            (Method::Delete, _) => self.remove(&asked.path, key),
            (method, body) => self.send(method, &asked.path, &body.unwrap_or_default(), key),
        }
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
        let text = text_at_most(response.body_mut().as_reader(), MOST_ANSWER).map_err(|error| {
            ApiError::new(ErrorCode::Unavailable, format!("the response could not be read: {error}"))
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
pub(crate) use weft_contracts::mcp::segment;

#[cfg(test)]
mod tests {
    use super::*;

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
