//! Cookies the sign-in pages set and read: `HttpOnly`, `SameSite=Lax`, `Path=/`, and whenever the control plane is
//! reached over HTTPS, `Secure` under a `__Host-` name, which no other host can set or replace (decision 0173). Only
//! that name is read: a cookie a script on an app set for the whole domain, under the plain name, is not.

use axum::http::{HeaderMap, header};
use weft_domain::own_cookie;

/// The browser's sign-in session (decision 0013).
pub(super) const SESSION: &str = "weft_session";
/// The OAuth `state` and where to go after, while GitHub has the browser.
pub(super) const OAUTH: &str = "weft_oauth";

fn https(public_url: &str) -> bool {
    public_url.starts_with("https://")
}

/// The cookie `name`, by the name it goes by for a control plane at `public_url`.
pub(super) fn read<'a>(headers: &'a HeaderMap, name: &str, public_url: &str) -> Option<&'a str> {
    let name = own_cookie(name, https(public_url));
    headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|value| value.split(';'))
        .find_map(|pair| pair.trim().strip_prefix(name.as_str())?.strip_prefix('='))
}

/// A `Set-Cookie` value for the whole of this host: `max_age` in seconds, 0 to clear it.
pub(super) fn set(name: &str, value: &str, max_age: u64, public_url: &str) -> String {
    let https = https(public_url);
    let secure = if https { "; Secure" } else { "" };
    let name = own_cookie(name, https);
    format!("{name}={value}; Path=/; Max-Age={max_age}; HttpOnly; SameSite=Lax{secure}")
}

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

    #[test]
    fn marks_cookies_secure_and_for_this_host_alone_over_https_only() {
        let kept = set(SESSION, "v", 60, HTTPS);
        assert_eq!(kept, "__Host-weft_session=v; Path=/; Max-Age=60; HttpOnly; SameSite=Lax; Secure");
        assert_eq!(set(OAUTH, "v", 0, HTTP), "weft_oauth=v; Path=/; Max-Age=0; HttpOnly; SameSite=Lax");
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
