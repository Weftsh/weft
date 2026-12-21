//! Signing an MCP client in with OAuth 2.1 and PKCE (decision 0161): a client on the person's own machine, the
//! loopback redirect it listens on, what an authorization asks for, and what the code it is given must match when it
//! is exchanged for a token. The control plane is the authorization server and the resource; nothing here does I/O.

use serde::{Deserialize, Serialize};

use crate::base64url;
use crate::time::Timestamp;

/// How long a code may wait to be exchanged: a client exchanges it as soon as its redirect is answered.
pub const CODE_SECONDS: u64 = 60;

/// What every client id starts with: the client's name and redirects follow, so registering keeps nothing.
const CLIENT_PREFIX: &str = "wmc1.";
/// Few enough, and short enough, that the largest sign-in a client can ask for still fits the cookie that carries it
/// through GitHub's sign-in, which holds 4 KB.
const MOST_REDIRECTS: usize = 4;
const LONGEST_REDIRECT: usize = 128;
const LONGEST_NAME: usize = 64;
const LONGEST_STATE: usize = 256;
/// What a client that gives no name is called on the page that asks the person.
const UNNAMED: &str = "An MCP client";

/// Why a client, a redirect or an authorization is refused before anything is sent back to it.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ClientRefused {
    #[error(
        "a redirect URI is a program on your own machine: http://127.0.0.1 or http://localhost, a port of 1024 or \
         more (a client registers it with or without one, and picks it at each sign-in) and a path of at most \
         {LONGEST_REDIRECT} characters, with no query or fragment"
    )]
    NotLoopback,
    #[error("a client registers at most {MOST_REDIRECTS} redirect URIs on your own machine")]
    Redirects,
    #[error("a client's name is at most {LONGEST_NAME} characters, none of them a control character")]
    Name,
    #[error("that is not a client id this control plane gave")]
    UnknownClient,
    #[error("the redirect URI is not one the client registered")]
    UnregisteredRedirect,
    #[error("the state is at most {LONGEST_STATE} visible ASCII characters")]
    State,
}

/// A redirect a program on the person's own machine listens on (RFC 8252's loopback redirect): `127.0.0.1` or
/// `localhost` (never `[::1]`, which a page's Content-Security-Policy cannot name), a port, and a path.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoopbackRedirect {
    uri: String,
    host: String,
    port: Option<u16>,
    path: String,
}

impl LoopbackRedirect {
    /// The redirect a sign-in asks for: `http://127.0.0.1:<port>/<path>` or `http://localhost:<port>/<path>`, with
    /// the port the client listens on for this one, from 1024 (no leading zero), and a path of letters, digits,
    /// `-._~/` and percent escapes; nothing else.
    pub fn parse(uri: &str) -> Result<Self, ClientRefused> {
        Self::registered(uri).filter(|redirect| redirect.port.is_some()).ok_or(ClientRefused::NotLoopback)
    }

    /// A redirect as a client registers it: the same, with or without a port, since the client picks its port at
    /// each sign-in (RFC 8252, section 7.3).
    #[must_use]
    pub fn registered(uri: &str) -> Option<Self> {
        let rest = uri.strip_prefix("http://").filter(|_| uri.len() <= LONGEST_REDIRECT)?;
        let (authority, path) = rest.split_at(rest.find('/')?);
        let (host, port) = match authority.split_once(':') {
            Some((host, port)) => (host, Some(port_of(port)?)),
            None => (authority, None),
        };
        (matches!(host, "127.0.0.1" | "localhost") && plain_path(path)).then(|| Self {
            uri: uri.to_owned(),
            host: host.to_owned(),
            port,
            path: path.to_owned(),
        })
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.uri
    }

    /// Where on the person's machine it listens, as the page that asks them shows it: `127.0.0.1:53682`.
    #[must_use]
    pub fn listener(&self) -> String {
        self.port.map_or_else(|| self.host.clone(), |port| format!("{}:{port}", self.host))
    }

    /// Its origin, which the page that sends the browser there names in its policy: `http://127.0.0.1:53682`.
    #[must_use]
    pub fn origin(&self) -> String {
        format!("http://{}", self.listener())
    }

    /// Whether a sign-in may ask for `asked` under this registered redirect: the same host and path, on any port.
    fn admits(&self, asked: &Self) -> bool {
        self.host == asked.host && self.path == asked.path
    }

    /// This redirect with `params` added as its query, each value percent-encoded.
    #[must_use]
    pub fn with(&self, params: &[(&str, &str)]) -> String {
        let query: Vec<String> =
            params.iter().map(|(name, value)| format!("{name}={}", encoded(value))).collect();
        format!("{}?{}", self.uri, query.join("&"))
    }
}

/// A port a program may listen on without root: 1024 to 65535, written as a browser writes it.
fn port_of(port: &str) -> Option<u16> {
    let written =
        (4..=5).contains(&port.len()) && !port.starts_with('0') && port.bytes().all(|b| b.is_ascii_digit());
    port.parse::<u16>().ok().filter(|p| written && *p >= 1024)
}

fn plain_path(path: &str) -> bool {
    let bytes = path.as_bytes();
    bytes.iter().enumerate().all(|(at, b)| match b {
        b'%' => bytes.get(at + 1..at + 3).is_some_and(|hex| hex.iter().all(u8::is_ascii_hexdigit)),
        b => b.is_ascii_alphanumeric() || b"-._~/".contains(b),
    })
}

/// `value` percent-encoded for a query: unreserved characters as they are, every other byte escaped.
fn encoded(value: &str) -> String {
    value
        .bytes()
        .map(|b| {
            if b.is_ascii_alphanumeric() || b"-._~".contains(&b) {
                char::from(b).to_string()
            } else {
                format!("%{b:02X}")
            }
        })
        .collect()
}

/// A client that registered: what it calls itself and the redirects on the person's machine it listens on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct McpClient {
    pub name: String,
    pub redirects: Vec<LoopbackRedirect>,
}

impl McpClient {
    /// A client from what it registered with: its name (or none) and its redirect URIs, of which only those on the
    /// person's own machine are kept (an editor that also lists a web redirect still signs in through its own).
    pub fn register(name: Option<&str>, redirects: &[&str]) -> Result<Self, ClientRefused> {
        let kept: Vec<LoopbackRedirect> =
            redirects.iter().filter_map(|r| LoopbackRedirect::registered(r)).collect();
        Self::new(name, kept)
    }

    fn new(name: Option<&str>, redirects: Vec<LoopbackRedirect>) -> Result<Self, ClientRefused> {
        let name = name.map(str::trim).filter(|n| !n.is_empty()).unwrap_or(UNNAMED);
        if name.chars().count() > LONGEST_NAME || name.chars().any(char::is_control) {
            return Err(ClientRefused::Name);
        }
        if redirects.is_empty() {
            return Err(ClientRefused::NotLoopback);
        }
        if redirects.len() > MOST_REDIRECTS {
            return Err(ClientRefused::Redirects);
        }
        Ok(Self { name: name.to_owned(), redirects })
    }

    /// Its client id, which carries its name and redirects: `wmc1.` and then them, in base64url.
    #[must_use]
    pub fn id(&self) -> String {
        let redirects = self.redirects.iter().map(LoopbackRedirect::as_str);
        let lines: Vec<&str> = std::iter::once(self.name.as_str()).chain(redirects).collect();
        format!("{CLIENT_PREFIX}{}", base64url::encode(lines.join("\n").as_bytes()))
    }

    /// The client a client id names, every line of it checked again: an id this control plane gave holds only
    /// redirects on the person's machine, so one that holds anything else was written by someone else.
    pub fn from_id(id: &str) -> Result<Self, ClientRefused> {
        let bytes =
            id.strip_prefix(CLIENT_PREFIX).and_then(base64url::decode).ok_or(ClientRefused::UnknownClient)?;
        let text = String::from_utf8(bytes).map_err(|_| ClientRefused::UnknownClient)?;
        let mut lines = text.split('\n');
        let name = lines.next().ok_or(ClientRefused::UnknownClient)?;
        let redirects = lines.map(LoopbackRedirect::registered).collect::<Option<Vec<_>>>();
        Self::new(Some(name), redirects.ok_or(ClientRefused::UnknownClient)?)
    }

    /// The redirect a sign-in asks for, if it is on the person's machine under one the client registered.
    #[must_use]
    pub fn redirect(&self, uri: &str) -> Option<LoopbackRedirect> {
        let asked = LoopbackRedirect::parse(uri).ok()?;
        self.redirects.iter().any(|registered| registered.admits(&asked)).then_some(asked)
    }
}

/// Whether `text` could be a PKCE verifier, or a challenge made from one: 43 to 128 of `A-Z a-z 0-9 - . _ ~`.
#[must_use]
pub fn pkce_value(text: &str) -> bool {
    (43..=128).contains(&text.len())
        && text.bytes().all(|b| b.is_ascii_alphanumeric() || b"-._~".contains(&b))
}

/// What a client asks `GET /oauth/authorize` for, as it sent it.
#[derive(Debug, Clone, Copy, Default)]
pub struct AuthorizationAsk<'a> {
    pub response_type: Option<&'a str>,
    pub client_id: Option<&'a str>,
    pub redirect_uri: Option<&'a str>,
    pub code_challenge: Option<&'a str>,
    pub code_challenge_method: Option<&'a str>,
    pub state: Option<&'a str>,
    pub resource: Option<&'a str>,
}

/// An authorization that may be put to the person: the client, where its code goes, and the challenge it is bound to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Authorization {
    pub client: McpClient,
    pub redirect: LoopbackRedirect,
    pub challenge: String,
    pub state: Option<String>,
}

impl Authorization {
    /// Where the person's browser goes with `code`.
    #[must_use]
    pub fn code_back(&self, code: &str) -> String {
        self.back(&[("code", code)])
    }

    /// Where the browser goes with OAuth's `error` and why.
    #[must_use]
    pub fn error_back(&self, error: &str, description: &str) -> String {
        self.back(&[("error", error), ("error_description", description)])
    }

    fn back(&self, params: &[(&str, &str)]) -> String {
        let mut all = params.to_vec();
        if let Some(state) = &self.state {
            all.push(("state", state));
        }
        self.redirect.with(&all)
    }
}

/// Why an authorization is refused: shown on the control plane's own page when the client or its redirect does not
/// check out (nothing is sent anywhere), or sent back to a redirect that does, as OAuth's `error`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AuthorizeRefused {
    Shown(ClientRefused),
    Sent { to: String },
}

fn resource_ok(asked: Option<&str>, allowed: &[&str]) -> bool {
    asked.is_none_or(|r| allowed.iter().any(|a| a.trim_end_matches('/') == r.trim_end_matches('/')))
}

/// The authorization `ask` stands for, checked against `resources` (public and optional MCP hosts).
pub fn authorize(ask: &AuthorizationAsk<'_>, resources: &[&str]) -> Result<Authorization, AuthorizeRefused> {
    let client = McpClient::from_id(ask.client_id.unwrap_or_default()).map_err(AuthorizeRefused::Shown)?;
    let redirect = client
        .redirect(ask.redirect_uri.unwrap_or_default())
        .ok_or(AuthorizeRefused::Shown(ClientRefused::UnregisteredRedirect))?;
    let state = ask.state.map(str::to_owned);
    if state.as_deref().is_some_and(|s| s.len() > LONGEST_STATE || !s.bytes().all(|b| b.is_ascii_graphic())) {
        return Err(AuthorizeRefused::Shown(ClientRefused::State));
    }
    let challenge = ask.code_challenge.unwrap_or_default().to_owned();
    let authorization = Authorization { client, redirect, challenge, state };
    let refuse = |error: &str, description: &str| AuthorizeRefused::Sent {
        to: authorization.error_back(error, description),
    };
    if ask.response_type != Some("code") {
        return Err(refuse("unsupported_response_type", "only `code` is supported"));
    }
    if ask.code_challenge_method != Some("S256") || !pkce_value(&authorization.challenge) {
        return Err(refuse("invalid_request", "a PKCE `code_challenge` made with `S256` is required"));
    }
    if !resource_ok(ask.resource, resources) {
        return Err(refuse("invalid_target", "this control plane serves only its own MCP endpoint"));
    }
    Ok(authorization)
}

/// What a code was issued for, sealed into the code itself; `nonce` makes it the code it is, used once.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct IssuedCode {
    pub client: String,
    pub redirect: String,
    pub challenge: String,
    pub login: String,
    pub team: String,
    /// Milliseconds since the epoch.
    pub expires_at: u64,
    pub nonce: String,
}

impl IssuedCode {
    #[must_use]
    pub fn new(
        authorization: &Authorization,
        login: &str,
        team: &str,
        now: Timestamp,
        nonce: String,
    ) -> Self {
        Self {
            client: authorization.client.id(),
            redirect: authorization.redirect.as_str().to_owned(),
            challenge: authorization.challenge.clone(),
            login: login.to_owned(),
            team: team.to_owned(),
            expires_at: now.as_millis().saturating_add(CODE_SECONDS * 1000),
            nonce,
        }
    }
}

/// What a client sends `POST /oauth/token`, as it sent it.
#[derive(Debug, Clone, Copy, Default)]
pub struct TokenAsk<'a> {
    pub grant_type: Option<&'a str>,
    pub code: Option<&'a str>,
    pub redirect_uri: Option<&'a str>,
    pub client_id: Option<&'a str>,
    pub code_verifier: Option<&'a str>,
    pub resource: Option<&'a str>,
}

/// Why a token is refused, as OAuth's `error` and its description.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum TokenRefused {
    #[error("{0}")]
    InvalidRequest(&'static str),
    #[error("only `authorization_code` is supported")]
    UnsupportedGrant,
    #[error("{0}")]
    InvalidGrant(&'static str),
    #[error("this control plane serves only its own MCP endpoint")]
    InvalidTarget,
}

impl TokenRefused {
    /// OAuth's name for it.
    #[must_use]
    pub const fn error(&self) -> &'static str {
        match self {
            Self::InvalidRequest(_) => "invalid_request",
            Self::UnsupportedGrant => "unsupported_grant_type",
            Self::InvalidGrant(_) => "invalid_grant",
            Self::InvalidTarget => "invalid_target",
        }
    }
}

/// What a token request must hold before its code is opened: every field, and a verifier PKCE could have made.
/// `resources` are the MCP endpoints this control plane serves.
pub fn token_ask(ask: &TokenAsk<'_>, resources: &[&str]) -> Result<(), TokenRefused> {
    if ask.grant_type != Some("authorization_code") {
        return Err(TokenRefused::UnsupportedGrant);
    }
    if ask.code.is_none_or(str::is_empty) || ask.redirect_uri.is_none() || ask.client_id.is_none() {
        return Err(TokenRefused::InvalidRequest("`code`, `redirect_uri` and `client_id` are required"));
    }
    if !ask.code_verifier.is_some_and(pkce_value) {
        return Err(TokenRefused::InvalidRequest("a PKCE `code_verifier` is required"));
    }
    if !resource_ok(ask.resource, resources) {
        return Err(TokenRefused::InvalidTarget);
    }
    Ok(())
}

/// Whether `code` may be exchanged by this request: for its own client and redirect, before it runs out, and with
/// the verifier whose challenge it carries (`verifier_challenge`, the verifier's SHA-256 in base64url).
pub fn exchange(
    code: &IssuedCode,
    ask: &TokenAsk<'_>,
    verifier_challenge: &str,
    now: Timestamp,
) -> Result<(), TokenRefused> {
    if now.as_millis() >= code.expires_at {
        return Err(TokenRefused::InvalidGrant("the code ran out: sign in again"));
    }
    if ask.client_id != Some(code.client.as_str()) || ask.redirect_uri != Some(code.redirect.as_str()) {
        return Err(TokenRefused::InvalidGrant("the code was given to another client or redirect"));
    }
    if verifier_challenge != code.challenge {
        return Err(TokenRefused::InvalidGrant("the code verifier does not match the code's challenge"));
    }
    Ok(())
}

#[cfg(test)]
#[path = "oauth_tests.rs"]
mod tests;
