//! A provider's lists, read whole. Each provider answers a list a page at a time, however many are asked for, and says
//! where the next is in its own way. A server on a page not read passes for one never made: its place under the
//! account's limit would be freed while its owner is billed for it. So a list is every page of it, or an error.

use std::fmt::Write as _;

use serde::de::DeserializeOwned;
use serde_json::Value;
use weft_ports::ProviderError;

use crate::{Api, read};

/// More pages than any list Weft reads has: a list that goes on past them is an answer Weft cannot read.
const MOST_PAGES: u32 = 50;

/// What to ask for a list's next page: a query parameter and its value.
pub(crate) type NextPage = (&'static str, String);

/// How one provider answers a list.
#[derive(Clone, Copy)]
pub(crate) struct Lists {
    /// The most it puts on a page.
    pub(crate) per_page: u32,
    /// What to ask for the page after an answer's; none after the last.
    pub(crate) next: fn(&Value) -> Result<Option<NextPage>, ProviderError>,
    /// What an answer that is an error says.
    pub(crate) message: fn(&Value) -> Option<String>,
}

impl Api {
    /// Everything the list at `path` holds, which each answer has under `key`.
    pub(crate) fn list<T: DeserializeOwned>(
        &self,
        token: &str,
        path: &str,
        key: &str,
    ) -> Result<Vec<T>, ProviderError> {
        let joined = if path.contains('?') { '&' } else { '?' };
        let first = format!("{path}{joined}per_page={}", self.lists.per_page);
        let (mut all, mut page) = (Vec::new(), first.clone());
        for _ in 0..MOST_PAGES {
            let body = self.ok(self.call("GET", token, &page, None)?, key, self.lists.message)?;
            let here: Vec<T> = read(body.get(key).cloned().unwrap_or_default(), self.name)?;
            all.extend(here);
            let Some((name, value)) = (self.lists.next)(&body)? else { return Ok(all) };
            page = format!("{first}&{name}={}", encoded(&value));
        }
        Err(ProviderError::Unavailable(format!("{}'s {key} go on past {MOST_PAGES} pages", self.name)))
    }
}

/// `value` as a query's: a cursor is the provider's own, and may hold any character.
fn encoded(value: &str) -> String {
    value.bytes().fold(String::with_capacity(value.len()), |mut out, byte| {
        if byte.is_ascii_alphanumeric() || b"-._~".contains(&byte) {
            out.push(char::from(byte));
        } else {
            let _ = write!(out, "%{byte:02X}");
        }
        out
    })
}
