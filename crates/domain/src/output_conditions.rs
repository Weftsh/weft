//! A build output route's `has` and `missing` (decision 0150): what a request must hold, or must not, for the route to
//! match, as Vercel's schema writes them. A condition reads the host, a header (by its name in any case), a cookie or
//! a query parameter (by its decoded name); with no value it asks only that the key be there. A value is a regular
//! expression the whole of the request's value matches, whose named groups fill the route's destination, headers and
//! transforms as its source's do, or tests (`eq`, `pre`, `gte` and the rest, with `re` a pattern as above) every one of
//! which it passes. Of a key the request has more than once, any value will do.

use serde::{Deserialize, Serialize};

use crate::KeyTest;

/// The part of a request a condition reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ConditionField {
    Host,
    Header,
    Cookie,
    Query,
}

/// What the request's value must be.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConditionValue {
    /// A regular expression the whole value matches; its named groups fill the route in.
    Pattern(String),
    /// Tests the value passes, every one, and a pattern (`re`) it matches as well, if any.
    Where { tests: Vec<KeyTest>, pattern: Option<String> },
}

/// One of a route's `has` or `missing`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OutputCondition {
    pub field: ConditionField,
    /// The header, cookie or query parameter; none for the host.
    pub key: Option<String>,
    pub value: Option<ConditionValue>,
}

/// What a route's conditions see of a request beside its query: its host, and its headers (names in lower case) as
/// the routes before it and the middleware have left them.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Seen {
    pub host: String,
    pub headers: Vec<(String, String)>,
}

impl Seen {
    /// The values the request holds for `field` under `key`, with `query` the request's query as the walk has it.
    pub(crate) fn values(
        &self,
        field: ConditionField,
        key: Option<&str>,
        query: Option<&str>,
    ) -> Vec<String> {
        let key = key.unwrap_or_default();
        match field {
            ConditionField::Host => vec![self.host.clone()],
            ConditionField::Header => self.named(key).map(str::to_owned).collect(),
            ConditionField::Cookie => self
                .named("cookie")
                .flat_map(|cookies| cookies.split(';'))
                .filter_map(|pair| pair.trim().split_once('='))
                .filter(|(name, _)| *name == key)
                .map(|(_, value)| value.to_owned())
                .collect(),
            ConditionField::Query => query
                .unwrap_or_default()
                .split('&')
                .filter(|pair| !pair.is_empty())
                .map(|pair| pair.split_once('=').unwrap_or((pair, "")))
                .filter(|(name, _)| crate::transforms::decoded(name) == key)
                .map(|(_, value)| crate::transforms::decoded(value))
                .collect(),
        }
    }

    fn named<'a>(&'a self, key: &'a str) -> impl Iterator<Item = &'a str> + 'a {
        self.headers
            .iter()
            .filter(move |(name, _)| name.eq_ignore_ascii_case(key))
            .map(|(_, value)| value.as_str())
    }
}

#[cfg(test)]
#[path = "output_conditions_tests.rs"]
mod tests;
