//! Who may open a preview (decisions 0009 and 0014), decided here on every request with no call out: a
//! session from GitHub sign-in, signed by the control plane for this host and bound to this browser, that the
//! project's policy still allows; or a bypass token. A browser with neither is sent to sign in.

use std::net::IpAddr;

use axum::http::{HeaderMap, HeaderValue, Method, StatusCode, Uri, header};
use axum::response::{IntoResponse, Response};
use weft_adapter_crypto::{Ed25519Check, RandomTokens};
use weft_contracts::{
    BYPASS_COOKIE, BYPASS_HEADER, HostRoute, PENDING_COOKIE, PREVIEW_AUTH_PATH, PREVIEW_COOKIE, PreviewGrant,
    PreviewSignIn, RouteEnvironment, SET_BYPASS_COOKIE_HEADER, SHARE_COOKIE, SHARE_PATH, SIGN_IN_PATH,
    ShareLink,
};
use weft_domain::{AccessPolicy, Decision, Environment, GitHubIdentity, ProjectId, Visitor, decide};
use weft_ports::{SignatureCheck, Tokens};

use crate::access::{At, Seen};
use crate::cookies::{cookie, either, own};
use crate::percent::{self, Malformed};
use crate::proxy::plain as text;
use crate::state::RouterState;

#[path = "let_in.rs"]
pub(crate) mod let_in;

/// How long a browser has to sign in before its verifier is gone.
const PENDING_SECONDS: u64 = 600;

/// A parameter of a sign-in request (where to send someone back), a malformed escape kept as written.
pub fn query(uri: &Uri, name: &str) -> Option<String> {
    percent::parameter(uri, name, Malformed::Keep)
}

fn encode(text: &str) -> String {
    text.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => char::from(b).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

/// Weft's cookie `name`, for this host alone: `Path=/` and no `Domain`, as a `__Host-` name must be.
fn set_cookie(state: &RouterState, name: &str, value: &str, max_age: u64) -> String {
    let secure = if state.scheme == "https" { "; Secure" } else { "" };
    format!("{}={value}; Path=/; Max-Age={max_age}; HttpOnly; SameSite=Lax{secure}", own(state, name))
}

fn redirect(to: &str, cookies: &[String]) -> Response {
    let mut response = (StatusCode::SEE_OTHER, [(header::LOCATION, to.to_owned())]).into_response();
    for cookie in cookies {
        if let Ok(value) = HeaderValue::try_from(cookie.as_str()) {
            response.headers_mut().append(header::SET_COOKIE, value);
        }
    }
    response
}

/// The grant in `text`, if the control plane signed it for this host and project, it was current at `at`, and
/// `verifier` is the one its challenge was made from.
fn valid(
    state: &RouterState,
    sign_in: &PreviewSignIn,
    route: &HostRoute,
    (text, verifier): (&str, &str),
    at: weft_domain::Timestamp,
) -> Option<PreviewGrant> {
    // Signed under the key sign-in names, or, while the control plane's secret key changes, any it checks under.
    let signed = |json: &[u8], signature: &[u8]| {
        Ed25519Check.verify(&sign_in.key, json, signature) || state.signed(json, signature)
    };
    let grant = PreviewGrant::decode(text, signed)?;
    let current = at.as_millis() < grant.expires_at;
    let ours = grant.host.eq_ignore_ascii_case(&route.host) && grant.project == route.project;
    (current && ours && RandomTokens.digest(verifier) == grant.challenge).then_some(grant)
}

/// What the project's policy says of the person a grant names, with the members and the policy as of the
/// newest routes.
fn decision(
    state: &RouterState,
    sign_in: &PreviewSignIn,
    route: &HostRoute,
    grant: &PreviewGrant,
    policy: &AccessPolicy,
) -> Decision {
    let Ok(project) = ProjectId::parse(&route.project) else {
        return Decision::Deny(weft_domain::Denied::NotAllowed);
    };
    let identity = GitHubIdentity {
        login: grant.login.clone(),
        orgs: grant.orgs.iter().cloned().collect(),
        teams: grant.teams.iter().cloned().collect(),
        team_member: sign_in.members.iter().any(|m| m.eq_ignore_ascii_case(&grant.login)),
    };
    let environment = match route.environment {
        RouteEnvironment::Preview => Environment::Preview,
        RouteEnvironment::Production => Environment::Production,
    };
    decide(policy, &project, environment, &Visitor::GitHub(identity), state.clock.now())
}

/// A request the gate let through: the cookies to set on its answer, and the person it let in by GitHub sign-in,
/// whom the app is told of (decision 0059). A share link, a bypass token or a host that asks nobody names nobody.
#[derive(Debug, Default)]
pub(crate) struct Passed {
    pub(crate) cookies: Vec<String>,
    pub(crate) person: Option<String>,
}

/// Lets the request through, or answers it here, and counts what it decided in the access log (decision 0059).
pub(crate) fn gate(
    state: &RouterState,
    route: &HostRoute,
    asked: &Asked<'_>,
    address: Option<IpAddr>,
) -> Result<Passed, Response> {
    let (seen, decided) = judge(state, route, asked);
    if let Some(seen) = seen {
        let at = At { project: &route.project, revision: &route.revision, host: &route.host };
        state.access.saw(state.clock.now().as_millis(), at, &seen, address);
    }
    decided
}

/// The parts of a request the gate reads.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Asked<'a> {
    pub(crate) method: &'a Method,
    pub(crate) uri: &'a Uri,
    pub(crate) headers: &'a HeaderMap,
    /// Whether the firewall found the request to be this server's own (`firewall::ThisServer`).
    pub(crate) this_server: bool,
    /// Who made it, for a call a private network let in (`calls::Internal`, decision 0167).
    pub(crate) internal: Option<&'a str>,
}

/// What the gate decided, and on whose word: none for a host that asks nobody.
type Judged = (Option<Seen>, Result<Passed, Response>);

/// What the gate decides about a request.
fn judge(state: &RouterState, route: &HostRoute, asked: &Asked<'_>) -> Judged {
    let Asked { method, uri, headers, this_server, internal } = *asked;
    // A call between the team's apps, which its networks decided: sign-in is for people.
    if let Some(caller) = internal {
        return (Some(Seen::Network(caller.to_owned())), Ok(Passed::default()));
    }
    let policy = state.access_of(&route.project);
    let production = route.environment == RouteEnvironment::Production;
    if production && !policy.protect_production {
        return (None, Ok(Passed::default()));
    }
    // Its crons and background jobs: the server's own requests, made with its own key, naming nobody.
    if this_server {
        return (Some(Seen::ThisServer), Ok(Passed::default()));
    }
    // Share links open previews only, never a protected production (decision 0020).
    if let Some(judged) = (!production).then(|| by_share(state, route, &policy, asked)).flatten() {
        return judged;
    }
    let sign_in = state.sign_in();
    if let Some(judged) =
        sign_in.as_ref().and_then(|sign_in| by_session(state, sign_in, route, &policy, asked))
    {
        return judged;
    }
    if let Some(cookies) = bypass(state, route, headers, production) {
        return (Some(Seen::BypassToken), Ok(Passed { cookies, person: None }));
    }
    let browser = matches!(*method, Method::GET | Method::HEAD)
        && headers.get(header::ACCEPT).and_then(|a| a.to_str().ok()).is_some_and(|a| a.contains("text/html"));
    match sign_in {
        Some(sign_in) if browser => {
            let path = uri.path_and_query().map_or("/", |p| p.as_str());
            let back = Back { route, port: host_port(headers), path };
            (Some(Seen::SentToSignIn), Err(send_to_sign_in(state, &sign_in, &back)))
        }
        _ => {
            let seen =
                if headers.contains_key(BYPASS_HEADER) { Seen::BadBypassToken } else { Seen::NoCredential };
            let refused = text(
                StatusCode::UNAUTHORIZED,
                &format!(
                    "This {} is open to people who sign in with GitHub: open it in a browser. Automation can \
                     send a bypass token (`weft bypass create`) in the {BYPASS_HEADER} header.",
                    if production { "site" } else { "preview" }
                ),
            );
            (Some(seen), Err(refused))
        }
    }
}

/// A share link being taken, or one this browser keeps that still works.
fn by_share(
    state: &RouterState,
    route: &HostRoute,
    policy: &AccessPolicy,
    asked: &Asked<'_>,
) -> Option<Judged> {
    if asked.uri.path() == SHARE_PATH {
        return Some(match take_share(state, route, policy, asked.uri) {
            Some((taken, id)) => (Some(Seen::ShareLink(id)), Err(taken)),
            None => (
                Some(Seen::BadShareLink),
                Err(text(
                    StatusCode::UNAUTHORIZED,
                    "This share link does not work: it ran out, it was revoked, it is for another project, or share \
                     links are turned off. Ask whoever sent it for a new one.",
                )),
            ),
        });
    }
    let kept = cookie(asked.headers, &own(state, SHARE_COOKIE))?;
    shared(state, route, policy, kept).map(|link| (Some(Seen::ShareLink(link.id)), Ok(Passed::default())))
}

/// The session a sign-in left in this browser, if it was good at `at`.
fn session(
    state: &RouterState,
    sign_in: &PreviewSignIn,
    route: &HostRoute,
    headers: &HeaderMap,
    at: weft_domain::Timestamp,
) -> Option<PreviewGrant> {
    let kept = cookie(headers, &own(state, PREVIEW_COOKIE))?;
    valid(state, sign_in, route, kept.rsplit_once('~')?, at)
}

/// A grant from sign-in being taken, or the session it left in this browser, judged by the policy as it is now.
fn by_session(
    state: &RouterState,
    sign_in: &PreviewSignIn,
    route: &HostRoute,
    policy: &AccessPolicy,
    asked: &Asked<'_>,
) -> Option<Judged> {
    if asked.uri.path() == PREVIEW_AUTH_PATH {
        // A grant that does not hold here is never answered with another trip to sign in, which could loop: the
        // person is told, and starts again from the preview.
        return Some(match take_grant(state, sign_in, route, asked.uri, asked.headers) {
            Some((taken, login)) => (Some(Seen::Person(login)), Err(taken)),
            None => (
                Some(Seen::BadSignInLink),
                Err(text(
                    StatusCode::UNAUTHORIZED,
                    "This sign-in link does not work here: it was made for another browser, or it ran out. Open \
                     the preview's address again to sign in.",
                )),
            ),
        });
    }
    let grant = session(state, sign_in, route, asked.headers, state.clock.now())?;
    Some(match decision(state, sign_in, route, &grant, policy) {
        Decision::Allow(_) => (
            Some(Seen::Person(grant.login.clone())),
            Ok(Passed { cookies: Vec::new(), person: Some(grant.login) }),
        ),
        Decision::Deny(_) | Decision::SignIn => {
            let refused = text(
                StatusCode::FORBIDDEN,
                &format!(
                    "{} is not allowed to open this preview. Someone just let in is let in as soon as this server \
                     hears of it, within seconds: reload in a moment.",
                    grant.login
                ),
            );
            (Some(Seen::Refused(grant.login)), Err(refused))
        }
    })
}

/// A bypass token from the header or the cookie it set: the cookies to set if it opens this preview.
fn bypass(
    state: &RouterState,
    route: &HostRoute,
    headers: &HeaderMap,
    production: bool,
) -> Option<Vec<String>> {
    let sent = headers.get(BYPASS_HEADER).and_then(|v| v.to_str().ok()).map(str::to_owned);
    let kept = cookie(headers, &own(state, BYPASS_COOKIE)).map(str::to_owned);
    let token = sent.clone().or(kept)?;
    if !state.bypass_allows(&route.project, &token, production) {
        return None;
    }
    let wants_cookie = headers.get(SET_BYPASS_COOKIE_HEADER).and_then(|v| v.to_str().ok()) == Some("true");
    Some(match sent.filter(|_| wants_cookie) {
        // Secure only where a browser would send it back: over HTTPS (as `set_cookie` does).
        Some(token) => {
            let secure = if state.scheme == "https" { "; Secure" } else { "" };
            vec![format!("{}={token}; Path=/; HttpOnly; SameSite=Lax{secure}", own(state, BYPASS_COOKIE))]
        }
        None => Vec::new(),
    })
}

/// The share link in `text`, if the control plane signed it for this route's project, it has not run out, it was not
/// revoked (decision 0186), and the project's policy lets share links in.
fn shared(state: &RouterState, route: &HostRoute, policy: &AccessPolicy, text: &str) -> Option<ShareLink> {
    let link = ShareLink::decode(text, |json, signature| state.signed(json, signature))?;
    let project = ProjectId::parse(&route.project).ok()?;
    let visitor = Visitor::ShareLink {
        project: ProjectId::parse(&link.project).ok()?,
        expires_at: weft_domain::Timestamp::from_millis(link.expires_at),
        id: link.id.clone(),
    };
    let decided = decide(policy, &project, Environment::Preview, &visitor, state.clock.now());
    matches!(decided, Decision::Allow(_)).then_some(link)
}

/// `/.weft/share?link=…`: keeps a good link in this browser until it runs out, and goes to the preview; with the
/// link's id, for the access log.
fn take_share(
    state: &RouterState,
    route: &HostRoute,
    policy: &AccessPolicy,
    uri: &Uri,
) -> Option<(Response, Option<String>)> {
    let text = query(uri, "link")?;
    let link = shared(state, route, policy, &text)?;
    let seconds = link.expires_at.saturating_sub(state.clock.now().as_millis()) / 1_000;
    Some((redirect("/", &[set_cookie(state, SHARE_COOKIE, &text, seconds)]), link.id))
}

/// Where sign-in sends the browser back to: the host, on the port it came in on, and the path.
struct Back<'a> {
    route: &'a HostRoute,
    port: Option<u16>,
    path: &'a str,
}

/// The port the browser named in its Host header: a router whose ports 80 and 443 were taken answers on another
/// (`router_port` in the install script), and sign-in must send the browser back there.
fn host_port(headers: &HeaderMap) -> Option<u16> {
    let (_, port) = headers.get(header::HOST)?.to_str().ok()?.rsplit_once(':')?;
    port.bytes().all(|b| b.is_ascii_digit()).then(|| port.parse().ok()).flatten()
}

/// Off to the control plane to sign in, keeping a fresh verifier in this browser.
fn send_to_sign_in(state: &RouterState, sign_in: &PreviewSignIn, back: &Back<'_>) -> Response {
    let verifier = RandomTokens.issue();
    let port = back.port.map(|port| format!(":{port}")).unwrap_or_default();
    let to = format!(
        "{}{SIGN_IN_PATH}?host={}&path={}&challenge={}&origin={}",
        sign_in.url,
        encode(&back.route.host),
        encode(back.path),
        encode(&RandomTokens.digest(&verifier)),
        encode(&format!("{}://{}{port}", state.scheme, back.route.host))
    );
    redirect(&to, &[set_cookie(state, PENDING_COOKIE, &verifier, PENDING_SECONDS)])
}

/// `/.weft/auth`: keeps the grant for this browser and goes on to the path, if it is good, with whom it lets in.
fn take_grant(
    state: &RouterState,
    sign_in: &PreviewSignIn,
    route: &HostRoute,
    uri: &Uri,
    headers: &HeaderMap,
) -> Option<(Response, String)> {
    let verifier = cookie(headers, &own(state, PENDING_COOKIE))?;
    let grant_text = query(uri, "grant")?;
    let grant = valid(state, sign_in, route, (&grant_text, verifier), state.clock.now())?;
    let path = query(uri, "path")
        .filter(|p| p.starts_with('/') && !p.starts_with("//"))
        .unwrap_or_else(|| "/".to_owned());
    let seconds = grant.expires_at.saturating_sub(state.clock.now().as_millis()) / 1_000;
    let session = set_cookie(state, PREVIEW_COOKIE, &format!("{grant_text}~{verifier}"), seconds);
    let cleared = set_cookie(state, PENDING_COOKIE, "", 0);
    Some((redirect(&path, &[session, cleared]), grant.login))
}

/// The request's `Cookie` header without Weft's own cookies, by either name, which are no business of the app's.
pub(crate) fn strip_credentials(headers: &mut HeaderMap) {
    let kept: Vec<String> = headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|value| value.split(';'))
        .map(str::trim)
        .filter(|pair| {
            let name = pair.split('=').next().unwrap_or_default();
            !pair.is_empty()
                && ![PREVIEW_COOKIE, PENDING_COOKIE, BYPASS_COOKIE, SHARE_COOKIE]
                    .iter()
                    .any(|ours| either(name, ours))
        })
        .map(str::to_owned)
        .collect();
    headers.remove(header::COOKIE);
    headers.remove(BYPASS_HEADER);
    if let Ok(value) = HeaderValue::try_from(kept.join("; "))
        .map_err(|_| ())
        .and_then(|v| if kept.is_empty() { Err(()) } else { Ok(v) })
    {
        headers.insert(header::COOKIE, value);
    }
}
