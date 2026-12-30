//! Cookies the sign-in pages set and read: `HttpOnly` but for the mark, `SameSite=Lax`, `Path=/`, and whenever the
//! control plane is reached over HTTPS, `Secure` under a `__Host-` name, which no other host can set or replace
//! (decision 0173). Only that name is read: a cookie a script on an app set for the whole domain, under the plain name,
//! is not.

use axum::http::{HeaderMap, header};
use weft_domain::own_cookie;
use weft_ports::Tokens;

/// The browser's sign-in session (decision 0013).
pub(super) const SESSION: &str = "weft_session";
/// The OAuth `state` and where to go after, while GitHub has the browser.
pub(super) const OAUTH: &str = "weft_oauth";
/// Tells the dashboard's scripts one sign-in from another, and is read by nothing here (decision 0259).
const MARK: &str = "weft_mark";

fn https(public_url: &str) -> bool {
    public_url.starts_with("https://")
}

/// The cookie `name`, by the name it goes by for a control plane at `public_url`.
pub(super) fn read<'a>(headers: &'a HeaderMap, name: &str, public_url: &str) -> Option<&'a str> {
    let name = own_cookie(name, https(public_url));
    // Among bytes: one cookie holding what no header's text may, set for the whole domain by a page beside this one, would
    // otherwise hide every other.
    let mut pairs =
        headers.get_all(header::COOKIE).iter().flat_map(|value| value.as_bytes().split(|byte| *byte == b';'));
    let value = pairs.find_map(|pair| pair.trim_ascii().strip_prefix(name.as_bytes())?.strip_prefix(b"="))?;
    std::str::from_utf8(value).ok()
}

/// A `Set-Cookie` value for the whole of this host: `max_age` in seconds, 0 to clear it.
pub(super) fn set(name: &str, value: &str, max_age: u64, public_url: &str) -> String {
    written(name, value, max_age, "; HttpOnly", public_url)
}

fn written(name: &str, value: &str, max_age: u64, http_only: &str, public_url: &str) -> String {
    let https = https(public_url);
    let secure = if https { "; Secure" } else { "" };
    let name = own_cookie(name, https);
    format!("{name}={value}; Path=/; Max-Age={max_age}{http_only}; SameSite=Lax{secure}")
}

/// Sets the mark of the sign-in whose session is `session`, for as long as that one's cookie. Only a sign-in may, or the
/// link into the demo: an
/// answer that did could come after its person signed out, and bring their mark back (`specs/tla/KeptAnswers.tla`).
pub(super) fn set_mark(tokens: &dyn Tokens, session: &str, max_age: u64, public_url: &str) -> String {
    written(MARK, &mark_of(tokens, session), max_age, "", public_url)
}

pub(super) fn clear_mark(public_url: &str) -> String {
    written(MARK, "", 0, "", public_url)
}

/// One way from the session's token, and under a label, so it is not the digest the database keeps.
fn mark_of(tokens: &dyn Tokens, session: &str) -> String {
    crate::demo::mark(session, tokens.digest(&format!("{MARK} of {session}")))
}

#[cfg(test)]
#[path = "mark_tests.rs"]
mod mark_tests;

#[cfg(test)]
mod tests {
    use axum::http::HeaderValue;

    use super::*;

    const HTTPS: &str = "https://cp.example";
    const HTTP: &str = "http://127.0.0.1:4700";

    #[test]
    fn finds_one_cookie_among_several() {
        let mut headers = HeaderMap::new();
        headers.insert(header::COOKIE, HeaderValue::from_static("a=1; weft_session=wbt_x; weft_sessionx=2"));
        assert_eq!(read(&headers, SESSION, HTTP), Some("wbt_x"));
        assert_eq!(read(&headers, "missing", HTTP), None);
    }

    /// A page on a site beside the control plane's sets a cookie for the whole domain with a name or a city in it.
    #[test]
    fn a_cookie_that_is_not_ascii_signs_nobody_out() {
        let mut headers = HeaderMap::new();
        let sent = b"city=G\xf6teborg; weft_session=wbt_x; weft_oauth=s\xf6";
        headers.insert(header::COOKIE, HeaderValue::from_bytes(sent).unwrap());
        assert_eq!(read(&headers, SESSION, HTTP), Some("wbt_x"));
        assert_eq!(read(&headers, OAUTH, HTTP), None, "one of its own that is no text is none");
    }

    #[test]
    fn marks_cookies_secure_and_for_this_host_alone_over_https_only() {
        let kept = set(SESSION, "v", 60, HTTPS);
        assert_eq!(kept, "__Host-weft_session=v; Path=/; Max-Age=60; HttpOnly; SameSite=Lax; Secure");
        assert_eq!(set(OAUTH, "v", 0, HTTP), "weft_oauth=v; Path=/; Max-Age=0; HttpOnly; SameSite=Lax");
        assert_eq!(
            clear_mark(HTTP),
            "weft_mark=; Path=/; Max-Age=0; SameSite=Lax",
            "scripts may read this one"
        );
    }

    #[test]
    fn over_https_reads_only_the_name_no_other_host_can_set() {
        // A session of the attacker's own, set for the whole domain by a script on an app that shares the control
        // plane's site: the dashboard would run as the attacker for whoever opened it.
        let mut headers = HeaderMap::new();
        headers.insert(header::COOKIE, HeaderValue::from_static("weft_session=wbt_attacker; weft_oauth=s.p"));
        assert_eq!((read(&headers, SESSION, HTTPS), read(&headers, OAUTH, HTTPS)), (None, None));
        headers.insert(
            header::COOKIE,
            HeaderValue::from_static("weft_session=wbt_planted; __Host-weft_session=wbt_x"),
        );
        assert_eq!(read(&headers, SESSION, HTTPS), Some("wbt_x"));
        assert_eq!(read(&headers, SESSION, HTTP), Some("wbt_planted"), "plain HTTP has the plain name alone");
    }
}
