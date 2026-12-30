//! Talking to the control plane. Every failure comes back as an `ApiError`, so the exit code follows its code.

use std::path::PathBuf;
use std::time::Duration;

use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Map, Value};
use weft_contracts::{ApiError, ErrorCode, IDEMPOTENCY_KEY_HEADER, Method, Operation};
use weft_ports::{MOST_ANSWER, text_at_most};
use weft_reach::Trust;

/// How long one call may take, a folder's archive sent whole on a slow link among them: a control plane that stops
/// answering ends the command rather than holding a script for good.
const CALL_WITHIN: Duration = Duration::from_secs(30 * 60);

/// Whom every call of a command takes a server's certificate from (decision 2231): Mozilla's authorities, and where those
/// refuse it, the ones in the file `SSL_CERT_FILE` names in `env`, the command's own environment. It says nothing when
/// those are what a call went by: scripts read what a command prints.
pub(crate) fn trust(env: &impl Fn(&str) -> Option<String>) -> Trust {
    Trust::new(env("SSL_CERT_FILE").filter(|file| !file.is_empty()).map(PathBuf::from))
}

pub(crate) struct Client {
    base: String,
    token: String,
    agent: ureq::Agent,
    trust: Trust,
    /// Sent with every write, so the same command run again with the same key happens once (decision 0031).
    idempotency_key: Option<String>,
}

impl std::fmt::Debug for Client {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Client").field("base", &self.base).finish_non_exhaustive()
    }
}

impl Client {
    pub(crate) fn new(base: &str, token: &str, trust: Trust) -> Self {
        // It keeps its connections, for `weft mcp` and a followed log, which call again and again: for a tenth of the 150
        // seconds that the control plane keeps an idle one, so none is closed there as a call is written on it.
        let agent = trust.agent(|config| {
            config
                .http_status_as_error(false)
                .timeout_global(Some(CALL_WITHIN))
                .max_idle_connections(10)
                .max_idle_age(Duration::from_secs(15))
        });
        Self {
            base: base.trim_end_matches('/').to_owned(),
            token: token.to_owned(),
            agent,
            trust,
            idempotency_key: None,
        }
    }

    /// Whom its calls trust, for a call of the same command to another server.
    pub(crate) fn trust(&self) -> &Trust {
        &self.trust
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
        let client = Client::new("http://127.0.0.1:1", "t", Trust::default());
        let error = client.get::<serde_json::Value>("/v1/projects").unwrap_err();
        assert_eq!(error.code, ErrorCode::Unavailable);
        assert!(
            error.message.starts_with("cannot reach the control plane at http://127.0.0.1:1"),
            "{}",
            error.message
        );
    }

    /// `weft mcp`, `weft run` and a followed log make one call after another.
    #[test]
    fn keeps_its_connection_for_the_next_call() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let client =
            Client::new(&format!("http://{}", listener.local_addr().unwrap()), "t", Trust::default());
        std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            // Nobody answers a second connection.
            drop(listener);
            let mut reader = std::io::BufReader::new(stream.try_clone().unwrap());
            for _ in 0..2 {
                let mut line = String::new();
                while line != "\r\n" {
                    line.clear();
                    std::io::BufRead::read_line(&mut reader, &mut line).unwrap();
                }
                std::io::Write::write_all(&mut stream, b"HTTP/1.1 200 OK\r\ncontent-length: 2\r\n\r\n{}")
                    .unwrap();
            }
        });
        for _ in 0..2 {
            assert_eq!(client.get::<Value>("/v1/me"), Ok(serde_json::json!({})));
        }
    }
}
