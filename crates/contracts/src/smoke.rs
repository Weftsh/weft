//! A preview's smoke test on the wire (decision 0084): what the server that built it says once its router routes it,
//! the grant that takes its own browser past the preview's sign-in, and where it keeps the screenshot.

use serde::{Deserialize, Serialize};
use weft_domain::{ScreenshotToken, SmokeTest};

use crate::bounded::Name;
use crate::preview::{hex, unhex};

/// The body of `POST /v1/agent/smoke-tests`: how one preview deployment answered `GET /` on the server sending it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SmokeReport {
    pub server: Name,
    pub project: Name,
    pub revision: Name,
    #[serde(deserialize_with = "crate::bounded::smoke")]
    pub smoke: SmokeTest,
}

/// The query parameter that hands the router a smoke test's grant, once.
pub const SMOKE_GRANT_PARAM: &str = "weft-smoke";

/// The cookie the router keeps the grant in, for the page's own requests after it.
pub const SMOKE_COOKIE: &str = "weft_smoke";

/// How long a grant holds, in seconds.
pub const SMOKE_GRANT_SECONDS: u64 = 120;

/// What a grant's HMAC key is derived for, from the server's own key, so those bytes sign nothing else.
pub const SMOKE_GRANT_PURPOSE: &str = "weft-smoke-grant";

/// Where, under the data directory, a deployment's screenshot is kept.
pub const SCREENSHOTS_DIR: &str = "screenshots";

/// The file a deployment's screenshot is kept in, under the data directory: `screenshots/<revision>/<token>.png`.
pub fn screenshot_file(revision: &weft_domain::RevisionId, token: &ScreenshotToken) -> String {
    format!("{SCREENSHOTS_DIR}/{revision}/{}.png", token.as_str())
}

fn grant_message(host: &str, until: u64) -> String {
    format!("weft-smoke\n{}\n{until}", host.to_ascii_lowercase())
}

/// A grant for `host` until `until` (seconds since the epoch): `<until>.<tag>`, the tag `sign`'s over the host and
/// that time.
pub fn smoke_grant(host: &str, until: u64, sign: impl FnOnce(&[u8]) -> Vec<u8>) -> String {
    format!("{until}.{}", hex(&sign(grant_message(host, until).as_bytes())))
}

/// Whether `text` is a grant for `host` that holds at `now` (seconds), by `verify`. One that says it holds for longer
/// than any grant is made for was not made here.
pub fn smoke_grant_holds(
    text: &str,
    host: &str,
    now: u64,
    verify: impl FnOnce(&[u8], &[u8]) -> bool,
) -> bool {
    let Some((until, tag)) = text.split_once('.') else { return false };
    let (Ok(until), Some(tag)) = (until.parse::<u64>(), unhex(tag)) else { return false };
    let current = now <= until && until <= now.saturating_add(SMOKE_GRANT_SECONDS);
    current && verify(grant_message(host, until).as_bytes(), &tag)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A stand-in MAC: the message reversed, so a test needs no crypto.
    fn sign(message: &[u8]) -> Vec<u8> {
        message.iter().rev().copied().collect()
    }

    fn verify(message: &[u8], tag: &[u8]) -> bool {
        sign(message) == tag
    }

    #[test]
    fn a_grant_holds_for_its_own_host_until_it_runs_out() {
        let grant = smoke_grant("Shop--App.preview.test", 1_120, sign);
        assert!(grant.starts_with("1120."), "{grant}");
        assert!(smoke_grant_holds(&grant, "shop--app.preview.test", 1_000, verify));
        assert!(smoke_grant_holds(&grant, "shop--app.preview.test", 1_120, verify));
        assert!(!smoke_grant_holds(&grant, "shop--app.preview.test", 1_121, verify), "run out");
        assert!(!smoke_grant_holds(&grant, "blog--app.preview.test", 1_000, verify), "another host");
        assert!(
            !smoke_grant_holds(&grant, "shop--app.preview.test", 999, verify),
            "longer than any grant holds"
        );
    }

    #[test]
    fn refuses_a_grant_whose_time_or_tag_was_changed() {
        let grant = smoke_grant("shop.test", 1_100, sign);
        let (_, tag) = grant.split_once('.').unwrap();
        for forged in
            [format!("1110.{tag}"), "1100.00".to_owned(), "1100".to_owned(), "x.y".to_owned(), String::new()]
        {
            assert!(!smoke_grant_holds(&forged, "shop.test", 1_000, verify), "{forged}");
        }
    }

    #[test]
    fn keeps_a_screenshot_under_its_deployment() {
        let revision = weft_domain::RevisionId::parse("rev_1").unwrap();
        let token = ScreenshotToken::parse("0123456789abcdef0123456789abcdef").unwrap();
        assert_eq!(
            screenshot_file(&revision, &token),
            "screenshots/rev_1/0123456789abcdef0123456789abcdef.png"
        );
    }
}
