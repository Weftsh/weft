//! DigitalOcean's Domains API: each call made with the operator's token, and its JSON envelope read
//! (`domain` / `domains` / `domain_record` / `domain_records`, `meta`, `links`). Calls block (`ureq`), so
//! they run on tokio's blocking pool.

use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

use serde_json::Value;
use weft_ports::{DnsError, MOST_ANSWER, text_at_most};

const CALL_LIMIT: Duration = Duration::from_secs(30);

/// What DigitalOcean says when a record being removed is not there.
pub(crate) const NO_SUCH_RECORD: u16 = 404;

/// DigitalOcean's Domains API at `base`, called with a token that may edit DNS in Weft's domains.
pub(crate) struct Api {
    base: String,
    token: String,
    http: ureq::Agent,
    /// How many calls it has made, by which a listing says what it cost.
    made: AtomicU32,
}

impl std::fmt::Debug for Api {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Api").field("base", &self.base).finish_non_exhaustive()
    }
}

#[derive(Clone, Copy)]
pub(crate) enum Call<'a> {
    Get(&'a [(&'a str, &'a str)]),
    Post(&'a Value),
    Delete,
}

/// A call's body, and whether a list has another page.
#[derive(Debug)]
pub(crate) struct Answer {
    pub(crate) body: Value,
    pub(crate) next_page: bool,
}

impl Api {
    pub(crate) fn at(base: &str, token: &str) -> Self {
        let http = ureq::Agent::config_builder()
            .http_status_as_error(false)
            .timeout_global(Some(CALL_LIMIT))
            // Its own host alone: a redirect is never followed (decision 0111).
            .max_redirects(0)
            // Each call on a connection of its own: DigitalOcean may close one kept for the next just as that call is
            // written on it (#2234).
            .max_idle_connections(0)
            .user_agent("weft-control-plane")
            .build()
            .into();
        Self {
            base: base.trim_end_matches('/').to_owned(),
            token: token.to_owned(),
            http,
            made: AtomicU32::new(0),
        }
    }

    pub(crate) fn calls(&self) -> u32 {
        self.made.load(Ordering::Relaxed)
    }

    /// The call's body when DigitalOcean says it succeeded; otherwise the error it gave. `allow` lists status
    /// codes that count as success (a record already gone, say).
    pub(crate) fn call(&self, call: Call<'_>, path: &str, allow: &[u16]) -> Result<Answer, DnsError> {
        self.made.fetch_add(1, Ordering::Relaxed);
        let url = format!("{}{path}", self.base);
        let auth = format!("Bearer {}", self.token);
        let sent = match call {
            Call::Get(query) => {
                self.http.get(&url).header("authorization", &auth).query_pairs(query.iter().copied()).call()
            }
            Call::Post(body) => self
                .http
                .post(&url)
                .header("authorization", &auth)
                .header("content-type", "application/json")
                .send_json(body),
            Call::Delete => self.http.delete(&url).header("authorization", &auth).call(),
        };
        let mut response = sent.map_err(|e| DnsError::Unavailable(format!("DigitalOcean: {e}")))?;
        let status = response.status().as_u16();
        let text = text_at_most(response.body_mut().as_reader(), MOST_ANSWER)
            .map_err(|e| DnsError::Unavailable(format!("DigitalOcean: {e}")))?;
        let body: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
        if (200..300).contains(&status) || allow.contains(&status) {
            let next_page = body.pointer("/links/pages/next").and_then(Value::as_str).is_some();
            return Ok(Answer { body, next_page });
        }
        let said = body
            .get("message")
            .and_then(Value::as_str)
            .or_else(|| body.get("id").and_then(Value::as_str))
            .unwrap_or("no message");
        Err(match status {
            401 | 403 => DnsError::Refused(format!(
                "DigitalOcean refused the token ({said}). It needs {} on the domains that hold Weft's names",
                crate::SCOPES
            )),
            429 => DnsError::limited(format!("DigitalOcean: {said}"), retry_after(&response)),
            500..=599 => DnsError::Unavailable(format!("DigitalOcean: {said}")),
            _ => DnsError::Refused(format!("DigitalOcean: {said}")),
        })
    }
}

/// How long the answer says to wait before another call, as it says it.
fn retry_after(response: &ureq::http::Response<ureq::Body>) -> Option<&str> {
    response.headers().get("retry-after")?.to_str().ok()
}

/// Runs a blocking call off the async executor.
pub(crate) async fn blocking<T: Send + 'static>(
    call: impl FnOnce() -> Result<T, DnsError> + Send + 'static,
) -> Result<T, DnsError> {
    tokio::task::spawn_blocking(call).await.map_err(|e| DnsError::Unavailable(e.to_string()))?
}
