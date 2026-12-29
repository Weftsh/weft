//! Cloudflare's API v4: each call made with the operator's token, and its envelope read (`success`, `errors`,
//! `result`, `result_info`). Calls block (`ureq`), so they run on tokio's blocking pool.

use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

use serde_json::Value;
use weft_ports::{DnsError, MOST_ANSWER, text_at_most};

const CALL_LIMIT: Duration = Duration::from_secs(30);

/// What Cloudflare says when a record being made is there already, and when one being removed is not.
pub(crate) const IDENTICAL_RECORD: i64 = 81058;
pub(crate) const NO_SUCH_RECORD: i64 = 81044;

/// Cloudflare's API at `base`, called with a token that may edit DNS in Weft's zones.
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

/// A call's `result`, and how many pages a list has.
#[derive(Debug)]
pub(crate) struct Answer {
    pub(crate) result: Value,
    pub(crate) pages: u64,
}

impl Api {
    pub(crate) fn at(base: &str, token: &str) -> Self {
        let http = ureq::Agent::config_builder()
            .http_status_as_error(false)
            .timeout_global(Some(CALL_LIMIT))
            // Its own host alone: a redirect is never followed (decision 0111).
            .max_redirects(0)
            // Each call on a connection of its own: Cloudflare may close one kept for the next just as that call is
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

    /// The call's answer when Cloudflare says it succeeded; otherwise the error it gave, with the codes of
    /// what it said (`allow` lists codes that count as success, as when a record is already as wanted).
    pub(crate) fn call(&self, call: Call<'_>, path: &str, allow: &[i64]) -> Result<Answer, DnsError> {
        self.made.fetch_add(1, Ordering::Relaxed);
        let url = format!("{}{path}", self.base);
        let auth = format!("Bearer {}", self.token);
        let sent = match call {
            Call::Get(query) => {
                self.http.get(&url).header("authorization", &auth).query_pairs(query.iter().copied()).call()
            }
            Call::Post(body) => self.http.post(&url).header("authorization", &auth).send_json(body),
            Call::Delete => self.http.delete(&url).header("authorization", &auth).call(),
        };
        let mut response = sent.map_err(|e| DnsError::Unavailable(format!("Cloudflare: {e}")))?;
        let status = response.status().as_u16();
        let text = text_at_most(response.body_mut().as_reader(), MOST_ANSWER)
            .map_err(|e| DnsError::Unavailable(format!("Cloudflare: {e}")))?;
        let body: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
        let errors = errors(&body);
        let succeeded =
            body.get("success").and_then(Value::as_bool) == Some(true) && (200..300).contains(&status);
        if succeeded || (!errors.is_empty() && errors.iter().all(|(code, _)| allow.contains(code))) {
            // ast-grep-ignore: json-as-unwrap-or — Cloudflare list replies omit total_pages on single-page results
            let pages = body.pointer("/result_info/total_pages").and_then(Value::as_u64).unwrap_or(1);
            let result = body.get("result").cloned().unwrap_or(Value::Null);
            return Ok(Answer { result, pages });
        }
        let said = match errors.is_empty() {
            true => format!("answered {status}"),
            false => errors
                .iter()
                .map(|(code, message)| format!("{message} ({code})"))
                .collect::<Vec<_>>()
                .join("; "),
        };
        Err(match status {
            401 | 403 => DnsError::Refused(format!(
                "Cloudflare refused the token: {said}. It needs Zone → DNS → Edit on the zones that hold Weft's domains"
            )),
            429 => DnsError::limited(format!("Cloudflare: {said}"), retry_after(&response)),
            500..=599 => DnsError::Unavailable(format!("Cloudflare: {said}")),
            _ => DnsError::Refused(format!("Cloudflare: {said}")),
        })
    }
}

/// The `errors` of a Cloudflare answer, as (code, message) pairs.
fn errors(body: &Value) -> Vec<(i64, String)> {
    let Some(errors) = body.get("errors").and_then(Value::as_array) else { return Vec::new() };
    errors
        .iter()
        .map(|e| {
            // ast-grep-ignore: json-as-unwrap-or — Cloudflare error objects may omit code/message; keep a pair anyway
            let code = e.get("code").and_then(Value::as_i64).unwrap_or_default();
            // ast-grep-ignore: json-as-unwrap-or — Cloudflare error objects may omit code/message; keep a pair anyway
            let message = e.get("message").and_then(Value::as_str).unwrap_or("no message");
            (code, message.to_owned())
        })
        .collect()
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
