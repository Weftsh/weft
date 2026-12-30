//! Signing an MCP client in with OAuth 2.1 and PKCE (decision 0161): a client, on the person's own machine or one of the
//! AI products on the web this control plane knows (decision 0241), what an authorization asks for, and what the code it is
//! given must match when it is exchanged for a token. The control plane is the authorization server and the resource; nothing here does I/O.

use crate::base64url;
use crate::client_access::READ_SCOPE;
use crate::one_line::OneLine;
use crate::time::Timestamp;

pub use self::asked::ClientAsked;
pub use self::code::{Allowed, IssuedCode, PersonsYes, Whom};
pub use self::redirect::{LoopbackRedirect, Redirect, WEB_REDIRECTS, WebRedirect};

#[path = "oauth_asked.rs"]
mod asked;
#[path = "oauth_code.rs"]
mod code;
#[path = "oauth_redirect.rs"]
mod redirect;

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
         {LONGEST_REDIRECT} characters, with no query or fragment; or, letter for letter, one of the pages on the web \
         this control plane knows: {}",
        redirect::known()
    )]
    NoRedirect,
    #[error("a client registers at most {MOST_REDIRECTS} redirect URIs")]
    Redirects,
    #[error(
        "a client's name is at most {LONGEST_NAME} characters, none of them a control character or one that turns the words around it"
    )]
    Name,
    #[error("that is not a client id this control plane gave")]
    UnknownClient,
    #[error("the redirect URI is not one the client registered")]
    UnregisteredRedirect,
    #[error("the state is at most {LONGEST_STATE} visible ASCII characters")]
    State,
}

/// A client that registered: what it calls itself, and where a code of its may go.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct McpClient {
    pub name: String,
    pub redirects: Vec<Redirect>,
}

impl McpClient {
    /// A client from what it registered with: its name (or none) and its redirect URIs, of which only those a
    /// code may go to are kept (an editor that also lists a web page of its own still signs in through its machine's).
    pub fn register(name: Option<&str>, redirects: &[&str]) -> Result<Self, ClientRefused> {
        let kept: Vec<Redirect> = redirects.iter().filter_map(|r| Redirect::registered(r)).collect();
        Self::new(name, kept)
    }

    fn new(name: Option<&str>, redirects: Vec<Redirect>) -> Result<Self, ClientRefused> {
        let name = name.map(str::trim).filter(|n| !n.is_empty()).unwrap_or(UNNAMED);
        if OneLine::<LONGEST_NAME>::new(name).as_str() != name {
            return Err(ClientRefused::Name);
        }
        if redirects.is_empty() {
            return Err(ClientRefused::NoRedirect);
        }
        if redirects.len() > MOST_REDIRECTS {
            return Err(ClientRefused::Redirects);
        }
        Ok(Self { name: name.to_owned(), redirects })
    }

    /// Its client id, which carries its name and redirects: `wmc1.` and then them, in base64url.
    #[must_use]
    pub fn id(&self) -> String {
        let redirects = self.redirects.iter().map(Redirect::as_str);
        let lines: Vec<&str> = std::iter::once(self.name.as_str()).chain(redirects).collect();
        format!("{CLIENT_PREFIX}{}", base64url::encode(lines.join("\n").as_bytes()))
    }

    /// The client a client id names, every line of it checked again: an id this control plane gave holds only
    /// redirects a code may go to, so one that holds anything else was written by someone else.
    pub fn from_id(id: &str) -> Result<Self, ClientRefused> {
        let bytes =
            id.strip_prefix(CLIENT_PREFIX).and_then(base64url::decode).ok_or(ClientRefused::UnknownClient)?;
        let text = String::from_utf8(bytes).map_err(|_| ClientRefused::UnknownClient)?;
        let mut lines = text.split('\n');
        let name = lines.next().ok_or(ClientRefused::UnknownClient)?;
        let redirects = lines.map(Redirect::registered).collect::<Option<Vec<_>>>();
        Self::new(Some(name), redirects.ok_or(ClientRefused::UnknownClient)?)
    }

    /// The redirect a sign-in asks for, if it is one the client registered.
    #[must_use]
    pub fn redirect(&self, uri: &str) -> Option<Redirect> {
        let asked = Redirect::parse(uri)?;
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
    pub scope: Option<&'a str>,
}

/// An authorization that may be put to the person: the client, where its code goes, and the challenge it is bound to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Authorization {
    pub client: McpClient,
    pub redirect: Redirect,
    pub challenge: String,
    pub state: Option<String>,
    /// Whether the client asked to read and for nothing more. What it is given is the person's to say, whatever it asked.
    pub asks_to_read: bool,
    /// Who answers the client: this control plane, as its metadata names it.
    pub issuer: String,
}

impl Authorization {
    /// Whether the person is offered reading alone first: for a client on the web, whose token someone else's servers
    /// keep, and for one that asked for no more.
    #[must_use]
    pub const fn reads_unless_said(&self) -> bool {
        self.asks_to_read || self.redirect.site().is_some()
    }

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
        self.redirect.answered(params, &self.issuer, self.state.as_deref())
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

/// The authorization `ask` stands for, checked against `resources` (public and optional MCP hosts), as `issuer` answers it.
pub fn authorize(
    ask: &AuthorizationAsk<'_>,
    resources: &[&str],
    issuer: &str,
) -> Result<Authorization, AuthorizeRefused> {
    let client = McpClient::from_id(ask.client_id.unwrap_or_default()).map_err(AuthorizeRefused::Shown)?;
    let redirect = client
        .redirect(ask.redirect_uri.unwrap_or_default())
        .ok_or(AuthorizeRefused::Shown(ClientRefused::UnregisteredRedirect))?;
    let state = ask.state.map(str::to_owned);
    if state.as_deref().is_some_and(|s| s.len() > LONGEST_STATE || !s.bytes().all(|b| b.is_ascii_graphic())) {
        return Err(AuthorizeRefused::Shown(ClientRefused::State));
    }
    let challenge = ask.code_challenge.unwrap_or_default().to_owned();
    let asks_to_read = ask.scope.is_some_and(|scope| scope.split(' ').all(|word| word == READ_SCOPE));
    let issuer = issuer.to_owned();
    let authorization = Authorization { client, redirect, challenge, state, asks_to_read, issuer };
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

/// Whether `code` may be exchanged by this request: for its own client and redirect, before it runs out, with the verifier
/// whose challenge it carries (`verifier_challenge`, the verifier's SHA-256 in base64url), and for no more than a client
/// at that redirect may be let do.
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
    if !Redirect::parse(&code.redirect).zip(code.access()).is_some_and(|(to, access)| to.takes(&access)) {
        return Err(TokenRefused::InvalidGrant("the code does not say what a client there may be let do"));
    }
    Ok(())
}

#[cfg(test)]
#[path = "oauth_only_reads_tests.rs"]
mod only_reads_tests;
#[cfg(test)]
#[path = "oauth_tests.rs"]
mod tests;
