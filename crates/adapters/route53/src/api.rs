//! Route 53's API: each request signed (SigV4) and its XML answer read, or the error it gave turned into what
//! the `Dns` port says. Calls block (`ureq`), so they run on tokio's blocking pool.

use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use weft_ports::{DnsError, MOST_ANSWER, text_at_most};

use crate::sigv4::{self, Credentials, Request, encode};
use crate::xml::{self, Element};

const CALL_LIMIT: Duration = Duration::from_secs(30);

/// What the key needs, said whenever Route 53 refuses it.
pub(crate) const NEEDS: &str =
    "route53:ListHostedZonesByName, route53:ListResourceRecordSets and route53:ChangeResourceRecordSets";

/// Route 53's API at `base` (`https://route53.amazonaws.com`, or a stand-in), called with an IAM key.
pub(crate) struct Api {
    base: String,
    host: String,
    credentials: Credentials,
    http: ureq::Agent,
    /// How many calls it has made, by which a listing says what it cost.
    made: AtomicU32,
}

impl std::fmt::Debug for Api {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Api")
            .field("base", &self.base)
            .field("credentials", &self.credentials)
            .finish_non_exhaustive()
    }
}

impl Api {
    /// `base` is a scheme and an authority, with no path: what follows it is signed as Route 53's own path.
    pub(crate) fn at(base: &str, credentials: Credentials) -> Self {
        let base = base.trim_end_matches('/').to_owned();
        let host = base.split_once("://").map_or(base.as_str(), |(_, rest)| rest).to_owned();
        let http = ureq::Agent::config_builder()
            .http_status_as_error(false)
            .timeout_global(Some(CALL_LIMIT))
            // Its own host alone: a redirect is never followed (decision 0111).
            .max_redirects(0)
            // Each call on a connection of its own: Route 53 may close one kept for the next just as that call is
            // written on it (#2234).
            .max_idle_connections(0)
            .user_agent("weft-control-plane")
            .build()
            .into();
        Self { base, host, credentials, http, made: AtomicU32::new(0) }
    }

    pub(crate) fn calls(&self) -> u32 {
        self.made.load(Ordering::Relaxed)
    }

    pub(crate) fn get(&self, path: &str, query: &[(&str, &str)]) -> Result<Element, DnsError> {
        self.call("GET", path, query, "")?.map_err(|failed| refusal(failed.status, failed.answer.as_ref()))
    }

    pub(crate) fn post(&self, path: &str, body: &str) -> Result<Element, DnsError> {
        self.call("POST", path, &[], body)?.map_err(|failed| refusal(failed.status, failed.answer.as_ref()))
    }

    /// A change batch. `Ok(Err(why))` when Route 53 would not take the batch as it stands (`InvalidChangeBatch`):
    /// a deletion that no longer matches what is there, or a creation of what is there already, as when another
    /// control plane changed the set meanwhile, which the caller reads again and makes afresh.
    pub(crate) fn change(&self, path: &str, body: &str) -> Result<Result<(), DnsError>, DnsError> {
        match self.call("POST", path, &[], body)? {
            Ok(_) => Ok(Ok(())),
            Err(failed) if failed.answer.as_ref().is_some_and(|a| a.name == "InvalidChangeBatch") => {
                Ok(Err(refusal(failed.status, failed.answer.as_ref())))
            }
            Err(failed) => Err(refusal(failed.status, failed.answer.as_ref())),
        }
    }

    /// The answer Route 53 gave, or what it said when it would not do it; an error only when it gave none.
    fn call(
        &self,
        method: &str,
        path: &str,
        query: &[(&str, &str)],
        body: &str,
    ) -> Result<Result<Element, Failed>, DnsError> {
        self.made.fetch_add(1, Ordering::Relaxed);
        let query: Vec<(String, String)> = query.iter().map(|(k, v)| (encode(k), encode(v))).collect();
        let request = Request { method, host: &self.host, path, query: &query, body: body.as_bytes() };
        let now = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or_default();
        let headers = sigv4::sign(&self.credentials, &request, now, sigv4::REGION, sigv4::SERVICE);
        let joined: Vec<String> = query.iter().map(|(k, v)| format!("{k}={v}")).collect();
        let url = match joined.is_empty() {
            true => format!("{}{path}", self.base),
            false => format!("{}{path}?{}", self.base, joined.join("&")),
        };
        let sent = match method {
            "POST" => {
                let mut post = self.http.post(&url).header("content-type", "application/xml");
                for (name, value) in &headers {
                    post = post.header(*name, value);
                }
                post.send(body.as_bytes())
            }
            _ => {
                let mut get = self.http.get(&url);
                for (name, value) in &headers {
                    get = get.header(*name, value);
                }
                get.call()
            }
        };
        let mut response = sent.map_err(|e| DnsError::Unavailable(format!("Route 53: {e}")))?;
        let status = response.status().as_u16();
        let text = text_at_most(response.body_mut().as_reader(), MOST_ANSWER)
            .map_err(|e| DnsError::Unavailable(format!("Route 53: {e}")))?;
        let answer = xml::parse(&text);
        match (status, answer) {
            (200..=299, Ok(answer)) => Ok(Ok(answer)),
            (200..=299, Err(e)) => {
                Err(DnsError::Unavailable(format!("Route 53 answered something else: {e}")))
            }
            (status, answer) => Ok(Err(Failed { status, answer: answer.ok() })),
        }
    }
}

/// A request Route 53 would not do: its status, and its error answer when it could be read.
struct Failed {
    status: u16,
    answer: Option<Element>,
}

/// What Route 53's error answer means for the port: a key it refuses, a zone it does not have, or a moment
/// when it cannot take more (throttled, busy, or a change made meanwhile that the next pass will see).
fn refusal(status: u16, answer: Option<&Element>) -> DnsError {
    let error = answer.and_then(|a| a.child("Error"));
    let code = error.and_then(|e| e.text_of("Code")).unwrap_or_default();
    let mut said: Vec<String> =
        error.and_then(|e| e.text_of("Message")).map(str::to_owned).into_iter().collect();
    if let Some(batch) = answer.filter(|a| a.name == "InvalidChangeBatch") {
        let messages = batch.child("Messages").into_iter().flat_map(|m| m.all("Message"));
        said.extend(messages.map(|m| m.text.trim().to_owned()));
    }
    let said = match (code, said.join("; ")) {
        ("", said) if said.is_empty() => format!("answered {status}"),
        ("", said) => said,
        (code, said) if said.is_empty() => code.to_owned(),
        (code, said) => format!("{code}: {said}"),
    };
    let busy = matches!(code, "PriorRequestNotComplete" | "ServiceUnavailable");
    match status {
        403 | 401 => {
            DnsError::Refused(format!("Route 53 refused the key ({said}). It needs {NEEDS} on Weft's zones"))
        }
        429 => DnsError::limited(format!("Route 53: {said}"), None),
        _ if code == "Throttling" => DnsError::limited(format!("Route 53: {said}"), None),
        500..=599 => DnsError::Unavailable(format!("Route 53: {said}")),
        _ if busy || answer.is_some_and(|a| a.name == "InvalidChangeBatch") => DnsError::Unavailable(
            format!("Route 53 did not take the change, which the next pass makes again: {said}"),
        ),
        _ => DnsError::Refused(format!("Route 53: {said}")),
    }
}

/// Runs a blocking call off the async executor.
pub(crate) async fn blocking<T: Send + 'static>(
    call: impl FnOnce() -> Result<T, DnsError> + Send + 'static,
) -> Result<T, DnsError> {
    tokio::task::spawn_blocking(call).await.map_err(|e| DnsError::Unavailable(e.to_string()))?
}
