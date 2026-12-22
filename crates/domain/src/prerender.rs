//! A build output's prerendered functions (decision 0148): what a function's `.prerender-config.json` says, as
//! `@vercel/build-utils`' `Prerender` defines it, and Vercel's rules for it. Which answer a request is kept by, what
//! the function is given, when a kept answer is fresh, and which answers are kept.
//!
//! The router keeps the answers (`bins/router/src/prerender.rs`); what can happen at once is
//! `specs/tla/PrerenderCache.tla`.

use serde::{Deserialize, Serialize};

/// The cookie whose value, equal to the bypass token, skips the cache (draft mode).
pub const BYPASS_COOKIE: &str = "__prerender_bypass";

/// The header whose value, equal to the bypass token, renders a kept answer again now.
pub const REVALIDATE_HEADER: &str = "x-prerender-revalidate";

/// One function's prerender config.
#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Prerender {
    /// Seconds a kept answer stays fresh; none: forever (`expiration: false`).
    pub expiration: Option<u64>,
    /// Seconds from its render after which a stale answer is no longer served (`staleExpiration`).
    #[serde(default)]
    pub stale_expiration: Option<u64>,
    /// Prerenders invalidated together.
    #[serde(default)]
    pub group: Option<u64>,
    /// The SHA-256 of `bypassToken`, in lowercase hex: the token itself is never kept in a deploy.
    #[serde(default)]
    pub bypass_digest: Option<String>,
    /// The answer before any render: a file under `.vercel/output/functions/`, `/` between plain names.
    #[serde(default)]
    pub fallback: Option<String>,
    /// The query parameters an answer is kept by: none listed, none; absent, the whole query.
    #[serde(default)]
    pub allow_query: Option<Vec<String>>,
    /// Whether the function is given the query (only the allowed parameters when `allow_query` is set).
    #[serde(default)]
    pub pass_query: bool,
    /// The request headers the function is given, besides `Host`; absent, all of a request it answers for one visitor,
    /// and none of the visitor's own where its answer is kept.
    #[serde(default)]
    pub allow_header: Option<Vec<String>>,
    /// Headers sent with the fallback.
    #[serde(default)]
    pub initial_headers: Vec<(String, String)>,
    /// The fallback's status.
    #[serde(default)]
    pub initial_status: Option<u16>,
}

impl std::fmt::Debug for Prerender {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Prerender")
            .field("expiration", &self.expiration)
            .field("group", &self.group)
            .field("bypass", &self.bypass_digest.is_some())
            .field("fallback", &self.fallback)
            .finish_non_exhaustive()
    }
}

/// How a kept answer stands, by its age.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Freshness {
    /// Served as it is.
    Fresh,
    /// Served as it is, and rendered again behind it.
    Stale,
    /// Past `staleExpiration`: rendered again while the visitor waits.
    Gone,
}

/// The query's parameters, as `name=value` pairs in the order they came.
fn pairs(query: Option<&str>) -> impl Iterator<Item = (&str, &str)> {
    query.unwrap_or_default().split('&').filter(|pair| !pair.is_empty()).map(|pair| {
        let (name, _) = pair.split_once('=').unwrap_or((pair, ""));
        (name, pair)
    })
}

impl Prerender {
    fn allowed(&self, name: &str) -> bool {
        self.allow_query.as_ref().is_none_or(|allowed| allowed.iter().any(|a| a == name))
    }

    /// What of a query an answer is kept by: the allowed parameters (all, with no `allowQuery`), sorted by name, `&`
    /// between them. Those of one name stay in the order they came: a function may read the first of them, or the last.
    #[must_use]
    pub fn query_key(&self, query: Option<&str>) -> String {
        let mut kept: Vec<(&str, &str)> = pairs(query).filter(|(name, _)| self.allowed(name)).collect();
        kept.sort_by_key(|(name, _)| *name);
        kept.into_iter().map(|(_, pair)| pair).collect::<Vec<_>>().join("&")
    }

    /// The query the function is given for the answer kept by `key`: none unless `passQuery`, and then the key itself,
    /// so what one visitor's query rendered is what every query kept by it would have.
    #[must_use]
    pub fn query_passed<'a>(&self, key: &'a str) -> Option<&'a str> {
        (self.pass_query && !key.is_empty()).then_some(key)
    }

    /// Whether the function, rendering an answer to keep, is given the request header `name`. Never
    /// `Accept-Encoding`: a kept answer is never compressed for one visitor and served to another.
    #[must_use]
    pub fn header_passed(&self, name: &str) -> bool {
        if name.eq_ignore_ascii_case("accept-encoding") {
            return false;
        }
        name.eq_ignore_ascii_case("host")
            || self
                .allow_header
                .as_ref()
                .is_none_or(|allowed| allowed.iter().any(|a| a.eq_ignore_ascii_case(name)))
    }

    /// How an answer whose render started `age_seconds` ago stands; `marked` when its group marked it stale.
    #[must_use]
    pub fn freshness(&self, age_seconds: u64, marked: bool) -> Freshness {
        if self.stale_expiration.is_some_and(|limit| age_seconds >= limit) {
            return Freshness::Gone;
        }
        match self.expiration {
            Some(fresh) if age_seconds >= fresh => Freshness::Stale,
            _ if marked => Freshness::Stale,
            _ => Freshness::Fresh,
        }
    }
}

/// Whether an answer with `status` is kept: a page (200), a redirect, or a page that is not there (404, 410). Any
/// other is answered and not kept, and the answer kept before it stays.
#[must_use]
pub fn kept_status(status: u16) -> bool {
    matches!(status, 200 | 301 | 302 | 303 | 307 | 308 | 404 | 410)
}

/// Whether a response header is kept with an answer: never `Set-Cookie`, which is one visitor's, nor what only one
/// connection's answer carries.
#[must_use]
pub fn kept_header(name: &str) -> bool {
    const LEFT: [&str; 8] = [
        "set-cookie",
        "connection",
        "keep-alive",
        "transfer-encoding",
        "te",
        "trailer",
        "upgrade",
        "content-length",
    ];
    !LEFT.iter().any(|left| name.eq_ignore_ascii_case(left))
}

#[cfg(test)]
#[path = "prerender_tests.rs"]
mod tests;
