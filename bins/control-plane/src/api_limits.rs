//! `WEFT_API_LIMIT`, `WEFT_TEAM_API_LIMIT`, `WEFT_APP_API_LIMIT` and `WEFT_SERVER_API_LIMIT` (decision 0184): how many
//! requests the API takes from one person or agent token, from one team's people and agent tokens together, from one
//! app's own key and from one server's agent, each `N/S` (N requests in S seconds) or `off`, and each on unless the
//! operator says otherwise. The operator's own tokens are never counted, and a request is counted only once its caller
//! is known.

use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use weft_domain::{RateCounts, RateLimit, Timestamp};

use crate::config::ConfigError;

/// How many callers, teams and servers a control plane counts at once (decision 0184), as a router counts visitors.
const MOST_COUNTED: usize = 100_000;

/// Each limit, `None` where the operator turned it off.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ApiLimits {
    /// Each member and agent token apart.
    pub caller: Option<RateLimit>,
    /// A team's members and agent tokens together; its apps and servers are not counted here.
    pub team: Option<RateLimit>,
    /// Each app's own key (one environment of one project), which calls at its visitors' pace, not a person's.
    pub app: Option<RateLimit>,
    /// Each server's agent.
    pub server: Option<RateLimit>,
}

impl Default for ApiLimits {
    /// 1,200 a minute from each caller, 6,000 from each team, app and server (decision 0184, "Why these numbers").
    fn default() -> Self {
        Self {
            caller: RateLimit::new(1_200, 60).ok(),
            team: RateLimit::new(6_000, 60).ok(),
            app: RateLimit::new(6_000, 60).ok(),
            server: RateLimit::new(6_000, 60).ok(),
        }
    }
}

impl ApiLimits {
    /// What the control plane says of them as it starts.
    pub fn said(&self) -> String {
        let each = |limit: Option<RateLimit>, whose: &str| match limit {
            Some(limit) => format!("{} from {whose}", rate_words(&limit)),
            None => format!("any number from {whose}"),
        };
        format!(
            "the API takes {}, {}, {} and {} (decision 0184)",
            each(self.caller, "each person and agent token"),
            each(self.team, "each team's people and agent tokens together"),
            each(self.app, "each app's own key"),
            each(self.server, "each server's agent"),
        )
    }
}

/// `1200 a minute`, `10 a second`, `5 in 90 seconds`.
pub(crate) fn rate_words(limit: &RateLimit) -> String {
    let requests = limit.requests();
    match limit.per_seconds() {
        1 => format!("{requests} a second"),
        60 => format!("{requests} a minute"),
        3_600 => format!("{requests} an hour"),
        86_400 => format!("{requests} a day"),
        seconds => format!("{requests} in {seconds} seconds"),
    }
}

/// The settings, read: each unset one is its default, and one that is neither `N/S` nor `off` is refused by name.
pub(crate) fn api_limits(get: &impl Fn(&str) -> Option<String>) -> Result<ApiLimits, ConfigError> {
    let default = ApiLimits::default();
    Ok(ApiLimits {
        caller: limit(get, "WEFT_API_LIMIT", default.caller)?,
        team: limit(get, "WEFT_TEAM_API_LIMIT", default.team)?,
        app: limit(get, "WEFT_APP_API_LIMIT", default.app)?,
        server: limit(get, "WEFT_SERVER_API_LIMIT", default.server)?,
    })
}

fn limit(
    get: &impl Fn(&str) -> Option<String>,
    name: &'static str,
    default: Option<RateLimit>,
) -> Result<Option<RateLimit>, ConfigError> {
    let Some(value) = get(name).map(|v| v.trim().to_owned()).filter(|v| !v.is_empty()) else {
        return Ok(default);
    };
    if value.eq_ignore_ascii_case("off") {
        return Ok(None);
    }
    let read = value.split_once('/').and_then(|(requests, seconds)| {
        RateLimit::new(requests.trim().parse().ok()?, seconds.trim().parse().ok()?).ok()
    });
    read.map(Some).ok_or(ConfigError::BadLimit(name, value))
}

/// This control plane's own counts of its callers: the calls each made, and whose refusals were written this minute.
#[derive(Debug, Default)]
pub(crate) struct Counted {
    pub(crate) calls: ApiCounts,
    pub(crate) refusals: ApiCounts,
    /// The refusals at preview sign-in logged this minute (decision 0059).
    pub(crate) kept_out: crate::refusals::Refusals,
    /// What each caller, team and visitor has had it do this minute, beside its calls.
    pub(crate) quotas: crate::quotas::Quotas,
}

/// When each caller, team and server counted may next ask, under one lock, so requests at once never share a slot.
#[derive(Debug)]
pub(crate) struct ApiCounts {
    counts: Mutex<RateCounts<String>>,
}

impl Default for ApiCounts {
    fn default() -> Self {
        Self::counting_at_most(MOST_COUNTED)
    }
}

impl ApiCounts {
    pub(crate) fn counting_at_most(most: usize) -> Self {
        Self { counts: Mutex::new(RateCounts::counting_at_most(most)) }
    }

    /// One request counted against `key` at `now`: let through, or how long until it may ask again.
    pub(crate) fn take(&self, key: String, limit: &RateLimit, now: Timestamp) -> Result<(), Duration> {
        self.counts.lock().unwrap_or_else(PoisonError::into_inner).take(key, limit, now)
    }
}

#[cfg(test)]
#[path = "api_limits_tests.rs"]
mod tests;
