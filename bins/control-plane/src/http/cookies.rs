//! Cookies the sign-in pages set and read: `HttpOnly`, `SameSite=Lax`, and `Secure` whenever the control
//! plane is reached over HTTPS.

use axum::http::{HeaderMap, header};

/// The browser's sign-in session (decision 0013).
pub(super) const SESSION: &str = "weft_session";
/// The OAuth `state` and where to go after, while GitHub has the browser.
pub(super) const OAUTH: &str = "weft_oauth";

pub(super) fn read<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
    headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|value| value.split(';'))
        .find_map(|pair| pair.trim().strip_prefix(name)?.strip_prefix('='))
}

/// A `Set-Cookie` value: `max_age` in seconds, 0 to clear it.
pub(super) fn set(name: &str, value: &str, path: &str, max_age: u64, public_url: &str) -> String {
    let secure = if public_url.starts_with("https://") { "; Secure" } else { "" };
    format!("{name}={value}; Path={path}; Max-Age={max_age}; HttpOnly; SameSite=Lax{secure}")
}

#[cfg(test)]
mod tests {
    use axum::http::HeaderValue;

    use super::*;

    #[test]
    fn finds_one_cookie_among_several() {
        let mut headers = HeaderMap::new();
        headers.insert(header::COOKIE, HeaderValue::from_static("a=1; weft_session=wbt_x; weft_sessionx=2"));
        assert_eq!(read(&headers, SESSION), Some("wbt_x"));
        assert_eq!(read(&headers, "missing"), None);
    }

    #[test]
    fn marks_cookies_secure_over_https_only() {
        assert!(set(SESSION, "v", "/", 60, "https://cp.example").ends_with("; Secure"));
        assert!(!set(SESSION, "v", "/", 60, "http://127.0.0.1:4700").contains("Secure"));
    }
}
