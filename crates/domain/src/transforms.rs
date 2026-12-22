//! A build output route's `transforms` (decision 0149): what a matching route does to the request's headers, its
//! query and the path its function is given, and to the response's headers, as SvelteKit's Vercel adapter writes
//! them (it deletes a visitor's own `__pathname` before its ISR routes add theirs).
//!
//! A transform names one key (a header, matched in any case, or a query parameter, by the name an app's
//! `URLSearchParams` reads), or tests every key there (`eq`, `neq`, `inc`, `ninc`, `pre`, `suf`, and `gt`, `gte`,
//! `lt`, `lte` on a key that reads as a number). `set` puts its arguments in place of what the key held, one value
//! each; `append` adds them; `delete` takes the key away. A key tested rather than named reaches only keys there.

use serde::{Deserialize, Serialize};

/// What a transform acts on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum TransformScope {
    RequestHeaders,
    RequestQuery,
    ResponseHeaders,
    /// The path the function is given: `set` only.
    RequestPath,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum TransformOp {
    Set,
    Append,
    Delete,
}

/// The keys a transform reaches.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum TransformKey {
    Named(String),
    /// Every key there that passes all of these.
    Where(Vec<KeyTest>),
}

/// One test of a key. A number bound is kept as written and read as a number when compared.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum KeyTest {
    Eq(String),
    Neq(String),
    In(Vec<String>),
    NotIn(Vec<String>),
    Prefix(String),
    Suffix(String),
    Above(String),
    AtLeast(String),
    Below(String),
    AtMost(String),
}

/// One of a route's `transforms`, its arguments filled with what the route's source captured once it matched.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Transform {
    pub scope: TransformScope,
    pub op: TransformOp,
    /// `None` only for the request's path.
    pub key: Option<TransformKey>,
    pub args: Vec<String>,
    /// For the request's path: a path an earlier route set is kept.
    #[serde(default)]
    pub fallback: bool,
    /// The variables `$NAME` in its arguments may name, filled from the project's (decision 0154).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub env: Vec<String>,
}

impl KeyTest {
    /// Whether `key` (a key's name, or a condition's value) passes the test.
    pub(crate) fn passes(&self, key: &str, any_case: bool) -> bool {
        let same = |a: &str, b: &str| if any_case { a.eq_ignore_ascii_case(b) } else { a == b };
        let folded = |text: &str| if any_case { text.to_ascii_lowercase() } else { text.to_owned() };
        let number = |bound: &str| Some((key.parse::<f64>().ok()?, bound.parse::<f64>().ok()?));
        match self {
            Self::Eq(value) => same(key, value),
            Self::Neq(value) => !same(key, value),
            Self::In(values) => values.iter().any(|value| same(key, value)),
            Self::NotIn(values) => !values.iter().any(|value| same(key, value)),
            Self::Prefix(start) => folded(key).starts_with(&folded(start)),
            Self::Suffix(end) => folded(key).ends_with(&folded(end)),
            Self::Above(bound) => number(bound).is_some_and(|(key, bound)| key > bound),
            Self::AtLeast(bound) => number(bound).is_some_and(|(key, bound)| key >= bound),
            Self::Below(bound) => number(bound).is_some_and(|(key, bound)| key < bound),
            Self::AtMost(bound) => number(bound).is_some_and(|(key, bound)| key <= bound),
        }
    }
}

impl TransformKey {
    /// Whether `key` is one this reaches: a header's name is matched in any case (`any_case`).
    #[must_use]
    pub fn reaches(&self, key: &str, any_case: bool) -> bool {
        match self {
            Self::Named(name) if any_case => name.eq_ignore_ascii_case(key),
            Self::Named(name) => name == key,
            Self::Where(tests) => tests.iter().all(|test| test.passes(key, any_case)),
        }
    }

    /// The keys among `present` this reaches, each once; a named key whether it is there or not.
    pub fn keys<'a>(&'a self, present: impl Iterator<Item = &'a str>, any_case: bool) -> Vec<String> {
        if let Self::Named(name) = self {
            return vec![name.clone()];
        }
        let mut keys: Vec<String> = Vec::new();
        for key in present.filter(|key| self.reaches(key, any_case)) {
            if !keys.iter().any(|seen| if any_case { seen.eq_ignore_ascii_case(key) } else { seen == key }) {
                keys.push(key.to_owned());
            }
        }
        keys
    }
}

impl Transform {
    /// `query` with this transform applied, if it is one of the query's.
    #[must_use]
    pub fn query(&self, query: Option<&str>) -> Option<String> {
        let (TransformScope::RequestQuery, Some(key)) = (self.scope, &self.key) else {
            return query.map(str::to_owned);
        };
        let pairs: Vec<&str> = query.unwrap_or_default().split('&').filter(|pair| !pair.is_empty()).collect();
        let name = |pair: &str| decoded(pair.split_once('=').map_or(pair, |(name, _)| name));
        let names: Vec<String> = pairs.iter().map(|pair| name(pair)).collect();
        let keys = key.keys(names.iter().map(String::as_str), false);
        let replaced = !matches!(self.op, TransformOp::Append);
        let mut kept: Vec<String> = pairs
            .iter()
            .filter(|pair| !(replaced && keys.contains(&name(pair))))
            .map(|pair| (*pair).to_owned())
            .collect();
        if self.op != TransformOp::Delete {
            for key in &keys {
                kept.extend(self.args.iter().map(|arg| format!("{}={}", encoded(key), encoded(arg))));
            }
        }
        (!kept.is_empty()).then(|| kept.join("&"))
    }

    /// This transform of the request's headers applied to `headers` (names in lower case), as the router applies it
    /// to the request: what the routes after it read.
    pub fn headers(&self, headers: &mut Vec<(String, String)>) {
        let Some(key) = &self.key else { return };
        let keys = match key {
            TransformKey::Named(name) => vec![name.to_ascii_lowercase()],
            TransformKey::Where(_) => key.keys(headers.iter().map(|(name, _)| name.as_str()), true),
        };
        if matches!(self.op, TransformOp::Set | TransformOp::Delete) {
            headers.retain(|(name, _)| !keys.iter().any(|key| key.eq_ignore_ascii_case(name)));
        }
        if matches!(self.op, TransformOp::Set | TransformOp::Append) {
            let added = keys
                .iter()
                .flat_map(|key| self.args.iter().map(|arg| (key.to_ascii_lowercase(), arg.clone())));
            headers.extend(added.collect::<Vec<_>>());
        }
    }

    /// The path a function is given once this transform has run, `earlier` being what it was given before.
    #[must_use]
    pub fn path(&self, earlier: Option<String>) -> Option<String> {
        if self.scope != TransformScope::RequestPath || self.op != TransformOp::Set {
            return earlier;
        }
        if self.fallback && earlier.is_some() {
            return earlier;
        }
        let path = self.args.first().filter(|path| origin_form(path)).cloned();
        path.or(earlier)
    }
}

/// A path as a request line carries it: from the root, with no query, fragment, space or control character.
fn origin_form(path: &str) -> bool {
    path.starts_with('/')
        // nosemgrep: path-checked-by-hand -- a request line's path, handed to the app and never to a browser.
        && !path.starts_with("//")
        && !path.chars().any(|c| matches!(c, '?' | '#') || c.is_whitespace() || c.is_control())
}

/// A query parameter's name or value as an app reads it: `+` as a space, `%xx` as its byte.
#[must_use]
pub fn decoded(text: &str) -> String {
    let bytes = text.as_bytes();
    let (mut out, mut i) = (Vec::with_capacity(bytes.len()), 0);
    while let Some(&byte) = bytes.get(i) {
        let hex = |at: usize| bytes.get(at).and_then(|b| char::from(*b).to_digit(16));
        match (byte, hex(i + 1), hex(i + 2)) {
            (b'%', Some(high), Some(low)) => {
                out.push(u8::try_from(high * 16 + low).unwrap_or(b'%'));
                i += 3;
            }
            (b'+', ..) => {
                out.push(b' ');
                i += 1;
            }
            _ => {
                out.push(byte);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// `text` as one query parameter's name or value: everything but letters, digits and `-._~` escaped.
pub(crate) fn encoded(text: &str) -> String {
    text.bytes()
        .map(|byte| match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                char::from(byte).to_string()
            }
            _ => format!("%{byte:02X}"),
        })
        .collect()
}

#[cfg(test)]
#[path = "transforms_tests.rs"]
mod tests;
