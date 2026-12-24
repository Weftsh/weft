//! The few pages the control plane serves to browsers (signing in), until the dashboard does.

use axum::http::header;
use axum::response::{Html, IntoResponse, Response};

use super::page_policy;

/// Text made safe to put in HTML.
pub(super) fn escape(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// The one style of every page here, which its policy names.
const STYLE: &str = "body{font: 16px/1.5 system-ui, sans-serif; max-width: 40rem; margin: 4rem auto; padding: 0 1rem; \
    color: #111214; overflow-wrap: anywhere} a{display: inline-block} button{font: inherit; padding: .6rem 1rem; border-radius: 8px; \
    border: 1px solid #111214; background: #111214; color: #fff} button.quiet{background: #fff; color: #111214} \
    .wrong{color: #a3260f} \
    fieldset{border: 0; margin: 1.5rem 0; padding: 0} legend{padding: 0; margin-bottom: .25rem; font-weight: 600} \
    fieldset label{display: flex; gap: .75rem; padding: .75rem 0; cursor: pointer} fieldset strong{display: block} \
    fieldset input{flex: none; width: 1.15rem; height: 1.15rem; margin: .2rem 0 0; accent-color: #111214} \
    fieldset > *{border-top: 1px solid #dcdcd8} fieldset > legend{border: 0} \
    .some ul{list-style: none; margin: 0 0 .75rem; padding: 0 0 0 1.9rem; max-height: 16rem; overflow: auto} \
    .some li label{padding: .4rem 0} \
    @supports selector(:has(a)){.some:not(:has(input[type=radio]:checked)) ul{display: none}}";

/// A page the control plane writes. It carries a policy that never looks at what it says (`page_policy::written`): no
/// script runs on it, so a value somebody forgot to escape is text out of place, never a program.
pub(super) struct Page {
    html: String,
    /// Where its form may send the browser on to, besides here.
    forms_to: Vec<String>,
}

impl Page {
    /// Lets the page's form send the browser on to `origins`: a program on the person's own computer (as
    /// `http://127.0.0.1:4810`), or the site of a client on the web. Browsers hold a form's redirects to `form-action` as
    /// well as its first request, all the way to the next page, so the CLI's sign-in page, answered by a 303 to the CLI,
    /// needs it.
    pub(super) fn sending_forms_to(self, origins: Vec<String>) -> Self {
        Self { forms_to: origins, ..self }
    }
}

impl IntoResponse for Page {
    fn into_response(self) -> Response {
        let policy = page_policy::written(STYLE, &self.forms_to);
        ([(header::CONTENT_SECURITY_POLICY, policy)], Html(self.html)).into_response()
    }
}

/// A whole page, its title and `body` in its one `main` landmark: `body` is HTML the caller has escaped.
pub(super) fn page(title: &str, body: &str) -> Page {
    let html = format!(
        "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\"><meta name=\"viewport\" \
         content=\"width=device-width, initial-scale=1\"><title>{title} · Weft</title><style>{STYLE}</style></head>\
         <body><main><h1>{title}</h1>{body}</main></body></html>",
        title = escape(title)
    );
    Page { html, forms_to: Vec::new() }
}

/// A page that goes on to `to` by itself, after `wait` seconds. Browsers hold a form's redirects to its page's
/// `form-action` all the way, and GitHub's to GitHub's: a redirect past that leaves the person where they were, told
/// nothing.
pub(super) fn going_on(title: &str, to: &str, wait: u8) -> Response {
    let body = format!("<p>Taking you on. <a href=\"{}\">Go there now</a></p>", escape(to));
    let goes =
        [(header::REFRESH, format!("{wait}; url={to}")), (header::CACHE_CONTROL, "no-store".to_owned())];
    (goes, page(title, &body)).into_response()
}

/// Percent-encodes everything but unreserved characters, for a query string.
pub(super) fn query_value(text: &str) -> String {
    text.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => char::from(b).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

/// One field of an `application/x-www-form-urlencoded` body, decoded.
pub(super) fn form_field(body: &str, name: &str) -> Option<String> {
    decoded(body.split('&').find_map(|pair| pair.strip_prefix(name)?.strip_prefix('='))?)
}

/// Every value of a field a form sends once for each box ticked.
pub(super) fn form_fields<'a>(body: &'a str, name: &'a str) -> impl Iterator<Item = String> + 'a {
    // One that does not decode is kept as sent, so it is counted, and is nothing its reader knows.
    let raw = body.split('&').filter_map(move |pair| pair.strip_prefix(name)?.strip_prefix('='));
    raw.map(|raw| decoded(raw).unwrap_or_else(|| raw.to_owned()))
}

fn decoded(raw: &str) -> Option<String> {
    let bytes = raw.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while let Some(&byte) = bytes.get(i) {
        match byte {
            b'+' => out.push(b' '),
            b'%' => {
                let hex = std::str::from_utf8(bytes.get(i + 1..i + 3)?).ok()?;
                out.push(u8::from_str_radix(hex, 16).ok()?);
                i += 2;
            }
            _ => out.push(byte),
        }
        i += 1;
    }
    String::from_utf8(out).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escapes_what_html_would_read_as_markup() {
        assert_eq!(escape("<a href=\"x\">&</a>"), "&lt;a href=&quot;x&quot;&gt;&amp;&lt;/a&gt;");
    }

    #[test]
    fn puts_what_it_shows_in_one_main_landmark() {
        let html = page("Let a program in", "<p>Asks</p>").html;
        assert_eq!(html.matches("<main>").count(), 1, "{html}");
        assert!(html.contains("<body><main><h1>Let a program in</h1><p>Asks</p></main></body>"), "{html}");
    }

    #[test]
    fn reads_back_what_it_encodes() {
        let value = "/v1/auth/cli?port=5&state=a b";
        let body = format!("next={}&other=1", query_value(value));
        assert_eq!(form_field(&body, "next").as_deref(), Some(value));
        assert_eq!(form_field("a=1+2", "a").as_deref(), Some("1 2"));
        assert_eq!(form_field("a=%zz", "a"), None);
        assert_eq!(form_fields("a=1&b=2&a=3+4&a=%zz", "a").collect::<Vec<_>>(), ["1", "3 4", "%zz"]);
    }
}
