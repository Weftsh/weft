//! Talking to the control plane. Every failure comes back as an `ApiError`, so the exit code follows its code.

use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Map, Value};
use weft_contracts::{ApiError, ErrorCode, Method, Operation};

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

    pub(crate) fn put<B: Serialize, T: DeserializeOwned>(&self, path: &str, body: &B) -> Result<T, ApiError> {
        let response =
            self.agent.put(&self.url(path)).header("Authorization", &self.bearer()).send_json(body);
        self.read(response)
    }

    pub(crate) fn delete<T: DeserializeOwned>(&self, path: &str) -> Result<T, ApiError> {
        let response = self.agent.delete(&self.url(path)).header("Authorization", &self.bearer()).call();
        self.read(response)
    }

    /// Performs `op` with `inputs`: those named in its path fill it, the rest are its JSON body.
    pub(crate) fn operation(&self, op: &Operation, inputs: &Map<String, Value>) -> Result<Value, ApiError> {
        let mut path = op.path.to_owned();
        let mut body = Map::new();
        let mut query = Vec::new();
        for (name, value) in inputs {
            let text = value.as_str().map_or_else(|| value.to_string(), str::to_owned);
            if op.in_path(name) {
                path = path.replace(&format!("{{{name}}}"), &segment(&text));
            } else if op.uses_query() {
                query.push(format!("{}={}", segment(name), segment(&text)));
            } else {
                body.insert(name.clone(), value.clone());
            }
        }
        if !query.is_empty() {
            path = format!("{path}?{}", query.join("&"));
        }
        match op.method {
            Method::Get => self.get(&path),
            Method::Post => self.post(&path, &Value::Object(body)),
            Method::Put => self.put(&path, &Value::Object(body)),
            Method::Delete => self.delete(&path),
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
