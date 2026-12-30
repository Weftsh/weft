//! Who gets through to a service that people open in a browser, decided here before a byte of the request reaches the
//! program behind it: a mistake in that program, or its first seconds, opens nothing. Whoever brings the service's
//! password gets in, on every path alike. The router has only the password's digest. Each request is judged by itself,
//! nothing is remembered, and nothing is logged: what a request brings here is the password.

use axum::extract::Request;
use axum::http::{HeaderMap, HeaderValue, Method, StatusCode, header};
use axum::response::Response;
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use weft_adapter_crypto::RandomTokens;
use weft_domain::RequestHost;
use weft_ports::Tokens;

use crate::cookies::{self, SERVICE_COOKIE};
use crate::percent::{self, Malformed};
use crate::proxy::plain as text;
use crate::state::RouterState;

/// What a service's door is opened by.
#[derive(Clone, Copy)]
pub(crate) struct Lock<'a> {
    /// The service, as `weft marketplace` names it.
    pub(crate) service: &'a str,
    /// The name to sign in with.
    pub(crate) user: &'a str,
    /// The SHA-256 of the password in hexadecimal, alone or as `Tokens::digest` writes it. Without one nobody gets in.
    pub(crate) digest: Option<&'a str>,
    /// The query parameter the service's program takes `base64(name:password)` in, if it has one.
    pub(crate) parameter: Option<&'a str>,
}

/// What the door says to a request.
pub(crate) enum Answer {
    /// Let in: the request as the program is sent it, and the cookie to set on what it answers.
    LetIn(Box<Request>, Option<HeaderValue>),
    /// It brought no password, or a wrong one: 401.
    SignIn(Response),
    /// Another host's page made it: 403.
    Refused(Response),
}

/// Judges `request`, which has come in (`entry::enter`), by `lock`.
pub(crate) fn judge(state: &RouterState, lock: &Lock<'_>, mut request: Request) -> Answer {
    if from_another_host(state, &request) {
        return Answer::Refused(text(
            StatusCode::FORBIDDEN,
            "A page of another site asked for this. Open this address itself.",
        ));
    }
    let cookie = cookies::own(state, SERVICE_COOKIE);
    let headers = request.headers();
    let kept = cookies::cookie(headers, &cookie).and_then(|kept| lock.opened_by(kept));
    let known = kept.is_some();
    let brought = kept
        .or_else(|| basic(headers).find_map(|sent| lock.opened_by(sent)))
        .or_else(|| lock.opened_by(&in_query(lock, &request)?));
    let Some(brought) = brought else { return Answer::SignIn(sign_in(lock, headers)) };
    let Ok(mut authorization) = HeaderValue::try_from(format!("Basic {brought}")) else {
        return Answer::SignIn(sign_in(lock, headers));
    };
    authorization.set_sensitive(true);
    let set = (!known && is_browser(headers)).then(|| set_cookie(state, &cookie, &brought)).flatten();
    let headers = request.headers_mut();
    crate::admitted::strip_credentials(headers);
    // Whichever of the three let it in, the program reads the same one, and asks nobody a second time.
    headers.insert(header::AUTHORIZATION, authorization);
    Answer::LetIn(Box::new(request), set)
}

impl Lock<'_> {
    /// `sent`, a `base64(name:password)`, if it is this service's name and password. What the password is checked by is
    /// compared whole with a SHA-256 made here, so a text that is none is like no password's.
    fn opened_by(&self, sent: &str) -> Option<String> {
        let digest = hex(self.digest?);
        let brought = String::from_utf8(STANDARD.decode(sent).ok()?).ok()?;
        let (user, password) = brought.split_once(':')?;
        let made = RandomTokens.digest(password);
        let opens = !password.is_empty() && user == self.user && hex(&made).eq_ignore_ascii_case(digest);
        opens.then(|| STANDARD.encode(&brought))
    }
}

/// A SHA-256's digits, without the `sha256:` that `Tokens::digest` writes before them.
fn hex(digest: &str) -> &str {
    digest.strip_prefix("sha256:").unwrap_or(digest)
}

/// What each `Authorization: Basic` of the request's carries.
fn basic(headers: &HeaderMap) -> impl Iterator<Item = &str> {
    let sent = headers.get_all(header::AUTHORIZATION).iter().filter_map(|value| value.to_str().ok());
    sent.filter_map(|value| {
        let (scheme, credentials) = value.split_once(' ')?;
        scheme.eq_ignore_ascii_case("basic").then(|| credentials.trim())
    })
}

/// What the service's query parameter carries. No base64 has a space in it: one is a `+` nobody escaped.
fn in_query(lock: &Lock<'_>, request: &Request) -> Option<String> {
    let sent = percent::parameter(request.uri(), lock.parameter?, Malformed::Refuse)?;
    Some(sent.replace(' ', "+"))
}

/// The one value of the header `name`, empty where it is there twice or is no text: a browser writes neither.
fn only<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
    let mut values = headers.get_all(name).iter();
    let first = values.next()?;
    Some(first.to_str().ok().filter(|_| values.next().is_none()).unwrap_or_default())
}

/// Whether a page of another host made the request, whatever credentials the browser added. A page of the same site is
/// one: other teams' apps are under the same domain. A link a person follows from there is none, unless it opens in a
/// frame, where that page could have them click what they do not see.
fn from_another_host(state: &RouterState, request: &Request) -> bool {
    let headers = request.headers();
    match only(headers, "sec-fetch-site") {
        // `none`: a person typed the address, or opened a bookmark.
        Some("same-origin" | "none") => false,
        Some(_) => {
            let page = only(headers, "sec-fetch-mode") == Some("navigate")
                && only(headers, "sec-fetch-dest") == Some("document");
            !(request.method() == Method::GET && page)
        }
        None => only(headers, "origin").is_some_and(|origin| !is_own(state, headers, origin)),
    }
}

/// Whether `origin` is the host the request is for, as its visitors reach it.
fn is_own(state: &RouterState, headers: &HeaderMap, origin: &str) -> bool {
    let usual = if state.scheme == "https" { 443 } else { 80 };
    let at = |host: RequestHost| (host.name().to_owned(), host.port().unwrap_or(usual));
    let from = origin.split_once("://").filter(|(scheme, _)| *scheme == state.scheme);
    let from = from.and_then(|(_, host)| RequestHost::parse(host)).map(at);
    from.is_some() && from == crate::entry::asked_host(headers).map(at)
}

/// Whether a browser made the request, which can keep a cookie: it says where from, or, an old one, asks for a page.
fn is_browser(headers: &HeaderMap) -> bool {
    let accept = headers.get(header::ACCEPT).and_then(|accept| accept.to_str().ok());
    headers.contains_key("sec-fetch-site") || accept.is_some_and(|accept| accept.contains("text/html"))
}

/// The cookie that keeps `brought` in this browser until it is closed: on a WebSocket a browser sends no header of a
/// page's choosing. A changed password ends it, as it ends the header.
fn set_cookie(state: &RouterState, name: &str, brought: &str) -> Option<HeaderValue> {
    let secure = if state.scheme == "https" { "; Secure" } else { "" };
    let set = format!("{name}={brought}; Path=/; HttpOnly; SameSite=Lax{secure}");
    let mut set = HeaderValue::try_from(set).ok()?;
    set.set_sensitive(true);
    Some(set)
}

/// The 401. It has a browser or a program ask for the password, but not for a script's request: the browser's box would
/// pop up over the page.
fn sign_in(lock: &Lock<'_>, headers: &HeaderMap) -> Response {
    let mut answer = text(
        StatusCode::UNAUTHORIZED,
        &format!(
            "This service opens with its name and password: `weft marketplace password {}` prints them.",
            lock.service
        ),
    );
    if only(headers, "sec-fetch-mode").is_none_or(|mode| mode == "navigate") {
        let ask = HeaderValue::from_static("Basic realm=\"Weft service\", charset=\"UTF-8\"");
        answer.headers_mut().insert(header::WWW_AUTHENTICATE, ask);
    }
    answer
}

#[cfg(test)]
#[path = "service_door_tests.rs"]
mod tests;
