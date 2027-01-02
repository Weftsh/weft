//! The Content-Security-Policy of every page the control plane serves (decision 0120), so a script slipped into a page
//! does not run. A page it writes itself has one that is the same whatever the page says: no script at all. A page of
//! the dashboard's, a file on its disk, has six inline scripts of Next's, which rules out `'unsafe-inline'` and a fixed
//! list of hashes: its own inline scripts and styles are each named by their SHA-256, read from the file and from
//! nothing else, as [`OnDisk`] holds; a policy read from a page as it is answered would name a script somebody slipped
//! into it too. The dashboard's requests go to the API here and to the routers of the team's servers, over HTTPS at an
//! app's name on Weft's domains (decision 0085).

use std::collections::BTreeSet;
use std::path::Path;

use axum::extract::State;
use axum::http::{HeaderValue, header};
use axum::response::Response;
use weft_contracts::Domains;

use crate::state::{AppState, Stores};

/// What a file that is not a page may do when opened on its own (an SVG, say), and a page that came with no policy:
/// nothing, and never in a frame.
pub(super) const NOT_A_PAGE: &str = "default-src 'none'; frame-ancestors 'none'";

/// The policy of a page the control plane writes with `style`: that style, its forms sent here and on to `forms_to`,
/// and nothing else.
pub(super) fn written(style: &str, forms_to: &[String]) -> HeaderValue {
    let forms_to: String = forms_to.iter().map(|origin| format!(" {origin}")).collect();
    let style = weft_adapter_crypto::csp_hash(style);
    let policy = format!(
        "default-src 'none'; style-src '{style}'; img-src 'self'; base-uri 'none'; form-action 'self'{forms_to}; \
         frame-ancestors 'none'"
    );
    HeaderValue::from_str(&policy).unwrap_or(HeaderValue::from_static(NOT_A_PAGE))
}

/// A page of the dashboard's as it is on disk: what a policy's hashes are made from, and no other text is.
pub(super) struct OnDisk(Vec<u8>);

impl OnDisk {
    pub(super) async fn read(file: &Path) -> Option<Self> {
        tokio::fs::read(file).await.ok().map(Self)
    }

    /// The page's policy: its own inline scripts and styles, and nothing else inline, reading from here and from the
    /// routers that serve apps on `domains`, and sending its product analytics to `analytics` where the control
    /// plane sends its own (issue 2573); without one, no origin outside itself is named for connecting.
    pub(super) fn policy(&self, domains: &Domains, analytics: Option<&str>) -> HeaderValue {
        std::str::from_utf8(&self.0).map_or(HeaderValue::from_static(NOT_A_PAGE), |html| {
            of_inline(&Inline::read(html), domains, analytics)
        })
    }

    pub(super) fn into_bytes(self) -> Vec<u8> {
        self.0
    }
}

fn of_inline(inline: &Inline, domains: &Domains, analytics: Option<&str>) -> HeaderValue {
    let named = |texts: &BTreeSet<String>| {
        texts.iter().map(|text| format!(" '{}'", weft_adapter_crypto::csp_hash(text))).collect::<String>()
    };
    let attributes = if inline.style_attributes.is_empty() { "" } else { " 'unsafe-hashes'" };
    let styles: BTreeSet<String> = inline.styles.union(&inline.style_attributes).cloned().collect();
    let analytics = analytics.map(|origin| format!(" {origin}")).unwrap_or_default();
    let policy = format!(
        "default-src 'self'; script-src 'self'{scripts}; style-src 'self'{attributes}{styles}; connect-src 'self' \
         https://*.{platform} https://*.{previews}{analytics}; object-src 'none'; base-uri 'none'; form-action 'self'; \
         frame-ancestors 'none'",
        scripts = named(&inline.scripts),
        styles = named(&styles),
        platform = domains.platform,
        previews = domains.previews,
    );
    HeaderValue::from_str(&policy).unwrap_or(HeaderValue::from_static(NOT_A_PAGE))
}

/// What a browser that reaches this control plane over HTTPS is told of every answer (decision 0183): to come back
/// over HTTPS alone for two years, as each server's router tells it of an app's names. Not of the names below this
/// one, which may be someone else's.
pub(super) const TRANSPORT_SECURITY: &str = "max-age=63072000";

/// Every answer says what it is, never to be sniffed as something else, and, where browsers reach this control plane
/// over HTTPS (`WEFT_PUBLIC_URL`), to come back over HTTPS alone. One that does not say how long it may be kept is kept
/// nowhere: it may hold a token, a team's variables or a server's install key, and a browser's disk and a proxy in
/// front both outlive the session that read it. A page that came with no policy runs nothing.
pub(super) async fn guard<S: Stores>(State(state): State<AppState<S>>, mut response: Response) -> Response {
    let headers = response.headers_mut();
    headers.entry(header::X_CONTENT_TYPE_OPTIONS).or_insert(HeaderValue::from_static("nosniff"));
    headers.entry(header::CACHE_CONTROL).or_insert(HeaderValue::from_static("no-store"));
    if state.public_url.starts_with("https://") {
        let strict = HeaderValue::from_static(TRANSPORT_SECURITY);
        headers.entry(header::STRICT_TRANSPORT_SECURITY).or_insert(strict);
    }
    let kind = headers.get(header::CONTENT_TYPE).and_then(|v| v.to_str().ok()).unwrap_or_default();
    if kind.starts_with("text/html") {
        headers.entry(header::CONTENT_SECURITY_POLICY).or_insert(HeaderValue::from_static(NOT_A_PAGE));
    }
    response
}

/// What a page runs or applies inline: the text of its `<script>` elements with no `src`, of its `<style>`
/// elements, and its `style` attributes, decoded as a browser reads them.
#[derive(Debug, Default, PartialEq, Eq)]
struct Inline {
    scripts: BTreeSet<String>,
    styles: BTreeSet<String>,
    style_attributes: BTreeSet<String>,
}

impl Inline {
    fn read(html: &str) -> Self {
        let mut inline = Self::default();
        let mut rest = html;
        while let Some(at) = rest.find('<') {
            rest = rest.get(at + 1..).unwrap_or_default();
            if let Some(after) = rest.strip_prefix("!--") {
                rest = after.find("-->").and_then(|end| after.get(end + 3..)).unwrap_or_default();
                continue;
            }
            let name_length = rest.find(|c: char| !c.is_ascii_alphanumeric()).unwrap_or(rest.len());
            if name_length == 0 || !rest.starts_with(|c: char| c.is_ascii_alphabetic()) {
                continue;
            }
            let name = rest.get(..name_length).unwrap_or_default().to_ascii_lowercase();
            let (attributes, after) = attributes(rest.get(name_length..).unwrap_or_default());
            rest = after;
            if let Some(style) = attributes.iter().find(|(key, _)| key == "style").map(|(_, value)| value) {
                inline.style_attributes.insert(style.clone());
            }
            if name != "script" && name != "style" {
                continue;
            }
            // Raw text, up to the element's end tag, as the browser reads it: no entity is decoded.
            let end = find_end(rest, &name).unwrap_or(rest.len());
            let text = rest.get(..end).unwrap_or_default().to_owned();
            rest = rest.get(end..).unwrap_or_default();
            if name == "style" {
                inline.styles.insert(text);
            } else if !attributes.iter().any(|(key, _)| key == "src") {
                inline.scripts.insert(text);
            }
        }
        inline
    }
}

/// Where `</name` starts in `text`, in any case.
fn find_end(text: &str, name: &str) -> Option<usize> {
    text.match_indices("</")
        .map(|(at, _)| at)
        .find(|at| text.get(at + 2..at + 2 + name.len()).is_some_and(|tag| tag.eq_ignore_ascii_case(name)))
}

/// A start tag's attributes (names in lower case, values decoded), and what follows its `>`.
fn attributes(tag: &str) -> (Vec<(String, String)>, &str) {
    let mut found = Vec::new();
    let mut rest = tag;
    loop {
        rest = rest.trim_start_matches(|c: char| c.is_ascii_whitespace() || c == '/');
        if rest.is_empty() {
            return (found, rest);
        }
        if let Some(after) = rest.strip_prefix('>') {
            return (found, after);
        }
        let end = rest
            .find(|c: char| c.is_ascii_whitespace() || matches!(c, '=' | '>' | '/'))
            .unwrap_or(rest.len());
        let name = rest.get(..end).unwrap_or_default().to_ascii_lowercase();
        rest = rest.get(end..).unwrap_or_default().trim_start();
        let Some(after) = rest.strip_prefix('=') else {
            found.push((name, String::new()));
            continue;
        };
        rest = after.trim_start();
        let (value, after) = match rest.chars().next() {
            Some(quote @ ('"' | '\'')) => {
                let inner = rest.get(1..).unwrap_or_default();
                let close = inner.find(quote).unwrap_or(inner.len());
                (inner.get(..close).unwrap_or_default(), inner.get(close + 1..).unwrap_or_default())
            }
            _ => {
                let close = rest.find(|c: char| c.is_ascii_whitespace() || c == '>').unwrap_or(rest.len());
                (rest.get(..close).unwrap_or_default(), rest.get(close..).unwrap_or_default())
            }
        };
        found.push((name, decode(value)));
        rest = after;
    }
}

/// An attribute's value as the browser reads it: its character references decoded.
fn decode(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    let mut rest = value;
    while let Some(at) = rest.find('&') {
        out.push_str(rest.get(..at).unwrap_or_default());
        rest = rest.get(at..).unwrap_or_default();
        let reference = rest.find(';').and_then(|end| rest.get(1..end).map(|name| (name, end)));
        let decoded = reference.and_then(|(name, end)| Some((character(name)?, end)));
        if let Some((c, end)) = decoded {
            out.push(c);
            rest = rest.get(end + 1..).unwrap_or_default();
        } else {
            out.push('&');
            rest = rest.get(1..).unwrap_or_default();
        }
    }
    out.push_str(rest);
    out
}

/// The character a reference names: the five XML names, and numbers in decimal or hexadecimal.
fn character(name: &str) -> Option<char> {
    let number = |digits: &str, radix| u32::from_str_radix(digits, radix).ok().and_then(char::from_u32);
    match name {
        "amp" => Some('&'),
        "lt" => Some('<'),
        "gt" => Some('>'),
        "quot" => Some('"'),
        "apos" => Some('\''),
        _ => match name.strip_prefix('#') {
            Some(hex) if hex.starts_with(['x', 'X']) => number(hex.get(1..)?, 16),
            Some(decimal) => number(decimal, 10),
            None => None,
        },
    }
}

#[cfg(test)]
#[path = "page_policy_tests.rs"]
mod tests;
