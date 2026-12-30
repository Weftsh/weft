//! Stripe's REST API: each call made with the operator's secret key and the pinned API version, form-encoded as
//! Stripe takes it, and its answer or its error read. Calls block (`ureq`), so they run on tokio's blocking pool.

use std::time::Duration;

use serde_json::Value;
use weft_ports::{BillingError, MOST_ANSWER, MOST_PAGES, text_at_most};

const CALL_LIMIT: Duration = Duration::from_secs(30);

/// The most Stripe lists on one page.
const PAGE: &str = "100";

/// The API version every call names, so what each field means never moves with the account's default
/// (decision 0087). Moving to a newer one is a change of its own, tested on its own.
pub(crate) const API_VERSION: &str = "2025-03-31.basil";

/// What Weft says of a 401 or a 403, whatever Stripe said: what is wrong is between Stripe and whoever runs this control
/// plane, and a person who asked for something has only to know whom to turn to.
pub(crate) const SETTINGS: &str = "this control plane's Stripe settings need a look from whoever runs it";

/// The words in the paths of the calls Weft makes; any other part of a path is an id.
const PATH_WORDS: [&str; 11] = [
    "v1",
    "prices",
    "promotion_codes",
    "checkout",
    "sessions",
    "expire",
    "subscriptions",
    "billing_portal",
    "customers",
    "balance_transactions",
    "invoices",
];

/// Stripe's API at `base`, called with the operator's secret key.
pub(crate) struct Api {
    base: String,
    key: String,
    /// The operator's price: which item of a subscription that has several is the plan's.
    pub(crate) plan_price: String,
    http: ureq::Agent,
}

impl std::fmt::Debug for Api {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Api").field("base", &self.base).finish_non_exhaustive()
    }
}

#[derive(Clone, Copy)]
pub(crate) enum Call<'a> {
    Get(&'a [(&'a str, &'a str)]),
    Post(&'a [(&'a str, &'a str)]),
    /// A POST with Stripe's `Idempotency-Key` (decision 0197: referral balance credits).
    PostIdempotent {
        form: &'a [(&'a str, &'a str)],
        key: &'a str,
    },
    Delete,
}

impl Call<'_> {
    /// The call as the log names it: its method and its path, `{id}` in the place of each id.
    fn named(self, path: &str) -> String {
        let method = match self {
            Self::Get(_) => "GET",
            Self::Post(_) | Self::PostIdempotent { .. } => "POST",
            Self::Delete => "DELETE",
        };
        let path = path.split_once('?').map_or(path, |(path, _)| path);
        let parts: Vec<_> = path
            .split('/')
            .map(|part| if part.is_empty() || PATH_WORDS.contains(&part) { part } else { "{id}" })
            .collect();
        format!("{method} {}", parts.join("/"))
    }
}

impl Api {
    pub(crate) fn at(base: &str, key: &str, plan_price: &str) -> Self {
        let http = ureq::Agent::config_builder()
            .http_status_as_error(false)
            .timeout_global(Some(CALL_LIMIT))
            // Its own host alone: a redirect is never followed (decision 0111).
            .max_redirects(0)
            // Each call on a connection of its own: Stripe may close one kept for the next just as that call is
            // written on it (#2234).
            .max_idle_connections(0)
            .user_agent("weft-control-plane")
            .build()
            .into();
        let base = base.trim_end_matches('/').to_owned();
        Self { base, key: key.to_owned(), plan_price: plan_price.to_owned(), http }
    }

    /// The object Stripe answered, or why not: `NotFound` for what it has no record of (`what` names it), `NoCustomer`
    /// when that is the customer a call named, `Refused` with Stripe's own message for any other refusal,
    /// `Unreachable` when it could not be asked, or when its answer was lost or cut short on the way: what it did or
    /// said is then not known. That Stripe has no record of a thing is read from its error's code, never from a bare
    /// 404, which a proxy between answers as well.
    ///
    /// Of a 401 or a 403 no text of Stripe's goes past here: it is `Refused` with `SETTINGS`, and a line in the log
    /// says its status and which call it was, for whoever runs the control plane.
    pub(crate) fn call(&self, call: Call<'_>, path: &str, what: &str) -> Result<Value, BillingError> {
        let answer = self.send(call, path)?;
        if about_the_settings(answer.status) {
            tracing::error!(status = answer.status, call = %call.named(path), "Stripe refused: {SETTINGS}");
        }
        answer.read(what)
    }

    /// What was answered, whatever it says: for a call that tells one refusal from another by its status.
    pub(crate) fn send(&self, call: Call<'_>, path: &str) -> Result<Answer, BillingError> {
        let url = format!("{}{path}", self.base);
        let auth = format!("Bearer {}", self.key);
        let sent = match call {
            Call::Get(query) => self
                .http
                .get(&url)
                .header("authorization", &auth)
                .header("stripe-version", API_VERSION)
                .query_pairs(query.iter().copied())
                .call(),
            Call::Post(form) => self
                .http
                .post(&url)
                .header("authorization", &auth)
                .header("stripe-version", API_VERSION)
                .send_form(form.iter().copied()),
            Call::PostIdempotent { form, key } => self
                .http
                .post(&url)
                .header("authorization", &auth)
                .header("stripe-version", API_VERSION)
                .header("idempotency-key", key)
                .send_form(form.iter().copied()),
            Call::Delete => self
                .http
                .delete(&url)
                .header("authorization", &auth)
                .header("stripe-version", API_VERSION)
                .call(),
        };
        let mut response = sent.map_err(|e| BillingError::Unreachable(e.to_string()))?;
        let status = response.status().as_u16();
        let text = text_at_most(response.body_mut().as_reader(), MOST_ANSWER).map_err(|e| e.to_string());
        let body = text.and_then(|text| serde_json::from_str::<Value>(&text).map_err(|e| e.to_string()));
        Ok(Answer { status, body })
    }
}

/// An answer to a call: its status, and its body or why that could not be read.
pub(crate) struct Answer {
    pub(crate) status: u16,
    body: Result<Value, String>,
}

impl Answer {
    /// Whether it is an error as Stripe words one, and not that of a proxy between.
    pub(crate) fn is_stripes_error(&self) -> bool {
        self.body.as_ref().is_ok_and(|body| body.pointer("/error/message").is_some())
    }

    /// The object it holds, or why there is none, as `Api::call` says.
    pub(crate) fn read(self, what: &str) -> Result<Value, BillingError> {
        let Self { status, body } = self;
        match status {
            200..=299 => body
                .map_err(|why| BillingError::Unreachable(format!("its answer did not arrive whole: {why}"))),
            400..=499 => Err(refusal(body.as_ref().ok(), status, what)),
            _ => Err(BillingError::Unreachable(message(body.as_ref().ok(), status))),
        }
    }
}

/// Whether an answer is about the key Weft calls with, and so about this control plane's settings.
fn about_the_settings(status: u16) -> bool {
    matches!(status, 401 | 403)
}

/// What a 4xx says: a 401 or a 403 `SETTINGS`, whatever its body holds, and any other what Stripe said. An id Stripe has
/// no record of is its code `resource_missing`: a 404 for one in the path, and a 400 for one in the form, where `param`
/// says which.
fn refusal(body: Option<&Value>, status: u16, what: &str) -> BillingError {
    if about_the_settings(status) {
        return BillingError::Refused(SETTINGS.to_owned());
    }
    let error = |field: &str| body?.get("error")?.get(field)?.as_str();
    let said = message(body, status);
    if error("code") == Some("resource_missing") {
        return match (error("param"), status) {
            (Some("customer"), _) => BillingError::NoCustomer(said),
            (_, 404) => BillingError::NotFound(what.to_owned()),
            _ => BillingError::Refused(said),
        };
    }
    if status == 404 && error("message").is_none() {
        return BillingError::Unreachable(format!("{status} from something that is not Stripe"));
    }
    BillingError::Refused(said)
}

/// What Stripe said was wrong, in its own words: a person has to read those of a 400. Never asked of a 401 or a 403,
/// whose words stay here (`refusal`).
fn message(body: Option<&Value>, status: u16) -> String {
    body.and_then(|body| body.pointer("/error/message"))
        .and_then(Value::as_str)
        .map_or_else(|| format!("Stripe answered {status}"), str::to_owned)
}

/// All that a list of Stripe's holds: `page` asks for one page with the query it is given and says whether there is
/// another, which starts after the last `id`. `what` names the list when it does not end.
pub(crate) fn every<T, E: From<BillingError>>(
    what: &str,
    id: impl Fn(&T) -> &str,
    page: impl Fn(&[(&str, &str)]) -> Result<(Vec<T>, bool), E>,
) -> Result<Vec<T>, E> {
    let mut all: Vec<T> = Vec::new();
    for _ in 0..MOST_PAGES {
        let mut query = vec![("limit", PAGE)];
        query.extend(all.last().map(|last| ("starting_after", id(last))));
        let (listed, more) = page(&query)?;
        all.extend(listed);
        if !more {
            return Ok(all);
        }
    }
    Err(BillingError::Refused(format!("it listed more than {MOST_PAGES} pages of {what}")).into())
}

/// A blocking call on tokio's blocking pool.
pub(crate) async fn blocking<T: Send + 'static, E: From<BillingError> + Send + 'static>(
    call: impl FnOnce() -> Result<T, E> + Send + 'static,
) -> Result<T, E> {
    tokio::task::spawn_blocking(call).await.map_err(|e| BillingError::Unreachable(e.to_string()))?
}
