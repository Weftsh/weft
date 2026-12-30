//! `GET /v1/auth/preview` (decisions 0014 and 0019): a router sends a browser here to sign in to a preview, or
//! to a project's production when the project protects it. The person signs in with GitHub if they have not,
//! the project's own policy decides, and an allowed person's browser goes back with a signed grant that counts
//! only alongside the verifier its router kept, until what GitHub said of them is a refresh window old
//! (decision 0072).

use axum::extract::{Query, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use serde::Deserialize;
use weft_application::AccountError;
use weft_contracts::{ACCESS_PROCESS, NamedGroups, PREVIEW_AUTH_PATH, PreviewGrant, SIGN_IN_PATH};
use weft_domain::{
    AccessPolicy, CustomDomain, Decision, Environment, GitHubAccount, LocalPath, PreviewLabel,
    ProductionLabel, Project, SignedIn, Timestamp, Visitor, decide, production_host, project_scope,
};

use weft_ports::{DomainStore, NewLogLine};

use super::cli_login::session;
use super::join;
use super::pages::{escape, page, query_value};
use crate::errors::because;
use crate::state::{AppState, Stores};

#[derive(Deserialize)]
pub(super) struct Ask {
    host: Option<String>,
    path: Option<String>,
    challenge: Option<String>,
    origin: Option<String>,
}

fn refused(status: StatusCode, title: &str, message: &str) -> Response {
    (status, page(title, &format!("<p>{}</p>", escape(message)))).into_response()
}

/// Something this page decides by could not be read, which is neither a yes nor a no: why is for the control plane's log.
fn unread(error: &impl std::fmt::Display) -> Response {
    let message = "Weft could not look up whether you may open this. Try again in a moment.";
    because(error, refused(StatusCode::SERVICE_UNAVAILABLE, "Could not sign you in", message))
}

/// Why nobody is signed in to a host.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum NotSent {
    NotTheHosts,
    PlainHttp,
}

/// Where a grant is sent: the origin of the very host it is for. Whoever asks for a grant holds the verifier it counts
/// with, so someone on a visitor's network who had it sent over plain HTTP could read it there and open the preview as
/// them: a control plane people reach over HTTPS sends none that way, but to this machine's own names.
#[derive(Debug, PartialEq, Eq)]
struct HostOrigin(String);

impl HostOrigin {
    /// `origin`, if it is `host`'s own, on its scheme's port or the one its router answers on.
    fn parse(origin: &str, host: &str, public_url: &str) -> Result<Self, NotSent> {
        let plain = origin.strip_prefix("http://");
        let rest = plain.or_else(|| origin.strip_prefix("https://")).ok_or(NotSent::NotTheHosts)?;
        let port = rest.strip_prefix(host).ok_or(NotSent::NotTheHosts)?;
        let number = |port: &str| port.bytes().all(|b| b.is_ascii_digit()) && port.parse::<u16>().is_ok();
        if !port.is_empty() && !port.strip_prefix(':').is_some_and(number) {
            return Err(NotSent::NotTheHosts);
        }
        let this_machine = host == "localhost" || host.ends_with(".localhost");
        if plain.is_some() && public_url.starts_with("https://") && !this_machine {
            return Err(NotSent::PlainHttp);
        }
        Ok(Self(origin.to_owned()))
    }
}

/// The host, the path to go back to, the router's challenge and the host's origin, if they are a host, a path
/// on it, a digest and that host's own origin.
fn checked(ask: &Ask, public_url: &str) -> Result<(String, LocalPath, String, HostOrigin), NotSent> {
    let host = ask.host.as_deref().ok_or(NotSent::NotTheHosts)?.to_ascii_lowercase();
    let path = ask.path.as_deref().and_then(LocalPath::parse).unwrap_or_else(LocalPath::root);
    let challenge = ask.challenge.as_deref().filter(|c| {
        (8..=100).contains(&c.len()) && c.bytes().all(|b| b.is_ascii_alphanumeric() || b == b':' || b == b'_')
    });
    let challenge = challenge.ok_or(NotSent::NotTheHosts)?.to_owned();
    let origin = HostOrigin::parse(ask.origin.as_deref().unwrap_or_default(), &host, public_url)?;
    Ok((host, path, challenge, origin))
}

/// This page's own address, asked for a grant to `origin`.
fn address(host: &str, path: &str, challenge: &str, origin: &str) -> String {
    format!(
        "{SIGN_IN_PATH}?host={}&path={}&challenge={}&origin={}",
        query_value(host),
        query_value(path),
        query_value(challenge),
        query_value(origin)
    )
}

/// Nobody is signed in over plain HTTP, but a router behind something that does TLS for it, and that was not told so,
/// says it is on plain HTTP: whoever is there goes on over HTTPS, to the same host.
fn over_plain_http(ask: &Ask) -> Response {
    let Ask { host, path, challenge, origin } = ask;
    let [host, path, challenge, origin] =
        [host, path, challenge, origin].map(|said| said.as_deref().unwrap_or_default());
    let there = address(host, path, challenge, &origin.replacen("http://", "https://", 1));
    let body = format!(
        "<p>Nobody is signed in where others on the network could read it. If this address answers over HTTPS too, <a \
         href=\"{}\">sign in to it over HTTPS</a>. Whoever runs its server sets WEFT_ROUTER_SCHEME=https on its \
         router, and nobody is asked this again.</p>",
        escape(&there)
    );
    (StatusCode::BAD_REQUEST, page("Not over plain HTTP", &body)).into_response()
}

/// The project `host` belongs to, whichever team's it is, and which deployment: a preview on the previews domain, or production
/// on its own host or one of its custom domains. Anything else is none of this control plane's. Scoped hosts are
/// found by their scope (decision 0195), so two teams' projects of the same name stay apart. Anyone may ask, signed in
/// or not, so each host is looked up by itself, never among every team's. `Err` is the answer when it could not be read
/// whose it is, which is not that it is nobody's.
async fn project_of<S: Stores>(
    state: &AppState<S>,
    host: &str,
) -> Result<Option<(Project, Environment)>, Response> {
    let projects = state.projects();
    if let Some(label) = PreviewLabel::from_host(host, &state.domains.previews) {
        let project = projects.at_scope(&label.scope).await.map_err(|error| unread(&error))?;
        let project = project.filter(|project| project.name == label.project);
        return Ok(project.map(|project| (project, Environment::Preview)));
    }
    if let Some(label) = ProductionLabel::from_host(host, &state.domains.platform) {
        let project = projects.at_scope(&label.scope).await.map_err(|error| unread(&error))?;
        let project = project.filter(|project| {
            project.name == label.project
                && production_host(&project.name, &project_scope(&project.id), &state.domains.platform)
                    == host
        });
        return Ok(project.map(|project| (project, Environment::Production)));
    }
    let Ok(domain) = CustomDomain::parse(host, &[]) else { return Ok(None) };
    let holder = state.custom_domains.holder(&domain).await.map_err(|error| unread(&error))?;
    let Some(id) = holder else { return Ok(None) };
    let project = projects.by_id(&id).await.map_err(|error| unread(&error))?;
    Ok(project.map(|project| (project, Environment::Production)))
}

/// What to tell someone the policy keeps out, and how they could be let in.
fn not_allowed(login: &str, host: &str, project: &Project, environment: Environment) -> Response {
    let how = if project.access.github_users.contains(login) {
        format!(
            "the {login} it is open to is another GitHub account, which had this login before you; someone on the \
             team can let you in with `weft access deny {0} user:{login}`, then `weft access allow {0} user:{login}`",
            project.name
        )
    } else if project.access == AccessPolicy::default() {
        format!("it is open to the team's members; a member can add you with `weft members add {login}`")
    } else {
        format!("someone on the team can let you in with `weft access allow {} user:{login}`", project.name)
    };
    let what = if environment == Environment::Preview { "this preview" } else { "this site" };
    refused(
        StatusCode::FORBIDDEN,
        "Not allowed",
        &format!("{login} is not allowed to open {what} ({host}): {how}."),
    )
}

/// `project`'s policy as it is for `account`: without the login they go by where the policy means somebody else by it,
/// who had it before them (decision 0219).
async fn policy_for<S: Stores>(
    state: &AppState<S>,
    project: &Project,
    account: &GitHubAccount,
) -> Result<AccessPolicy, AccountError> {
    let mut policy = project.access.clone();
    if policy.github_users.contains(account.login().as_str())
        && !state.accounts().is_named(&project.id, account).await?
    {
        policy.github_users.remove(account.login().as_str());
    }
    Ok(policy)
}

pub(super) async fn sign_in<S: Stores>(
    State(state): State<AppState<S>>,
    headers: HeaderMap,
    Query(ask): Query<Ask>,
) -> Response {
    if state.github.is_none() {
        return refused(
            StatusCode::NOT_FOUND,
            "Sign-in is off",
            "GitHub sign-in is not set up on this control plane.",
        );
    }
    let (host, path, challenge, origin) = match checked(&ask, &state.public_url) {
        Ok(asked) => asked,
        Err(NotSent::NotTheHosts) => {
            return refused(
                StatusCode::BAD_REQUEST,
                "Not a preview",
                "Open the preview's own address to sign in to it.",
            );
        }
        Err(NotSent::PlainHttp) => return over_plain_http(&ask),
    };
    let (project, environment) = match project_of(&state, &host).await {
        Ok(Some(found)) => found,
        Ok(None) => {
            return refused(
                StatusCode::NOT_FOUND,
                "No such preview",
                &format!("{host} is not a preview of this team's projects."),
            );
        }
        Err(unread) => return unread,
    };
    if environment == Environment::Production && !project.access.protect_production {
        return refused(
            StatusCode::BAD_REQUEST,
            "Nothing to sign in to",
            &format!("{host} is public: open it directly."),
        );
    }
    let now = state.clock.now();
    let session = match session(&state, &headers).await {
        Ok(session) => session,
        Err(error) => return unread(&error),
    };
    // What GitHub said of their organisations and teams counts for one refresh window (decision 0072): past it, the
    // browser goes through GitHub again, which says it afresh, before a grant is signed.
    let here = address(&host, path.as_str(), &challenge, &origin.0);
    let Some(session) = session.filter(|session| session.fresh(now)) else {
        let to = format!("/v1/auth/github?next={}", query_value(&here));
        return (StatusCode::SEE_OTHER, [(header::LOCATION, to)]).into_response();
    };
    let asked = Asked { host, path, challenge, origin, here };
    decided(&state, asked, (&project, environment), &session, now)
        .await
        .unwrap_or_else(|error| unread(&error))
}

/// A grant asked for, checked, and the address of this page that asks for it.
struct Asked {
    host: String,
    path: LocalPath,
    challenge: String,
    origin: HostOrigin,
    here: String,
}

/// What the project's policy answers whoever is signed in. `Err` when something it goes by could not be read: then it
/// has answered nothing, and nothing is written of a refusal.
async fn decided<S: Stores>(
    state: &AppState<S>,
    Asked { host, path, challenge, origin, here }: Asked,
    (project, environment): (&Project, Environment),
    session: &SignedIn,
    now: Timestamp,
) -> Result<Response, AccountError> {
    let account = session.user.account();
    let login = account.login().clone();
    let member = state.accounts().is_member(&project.team, &account).await?;
    let policy = policy_for(state, project, &account).await?;
    let person = session.user.identity(member);
    let groups = NamedGroups::by(&policy, &person);
    let visitor = Visitor::GitHub(person);
    Ok(match decide(&policy, &project.id, environment, &visitor, now) {
        Decision::Allow(_) => {
            let grant = PreviewGrant {
                host,
                project: project.id.to_string(),
                login: login.to_string(),
                github_id: Some(account.id()),
                groups,
                issued_at: now.as_millis(),
                expires_at: session.refresh_by().as_millis(),
                challenge,
            };
            let token = grant.encode(|json| state.signer.sign(json));
            let to = format!(
                "{}{PREVIEW_AUTH_PATH}?grant={}&path={}",
                origin.0,
                query_value(&token),
                query_value(path.as_str())
            );
            (StatusCode::SEE_OTHER, [(header::LOCATION, to)]).into_response()
        }
        Decision::Deny(_) | Decision::SignIn => {
            // Its team has asked them: once they say yes they are on it, and back here.
            let asked = state.accounts().invited(&account).await?;
            if asked.iter().any(|invitation| invitation.team == project.team) {
                return Ok((StatusCode::SEE_OTHER, [(header::LOCATION, join::before(&here))]).into_response());
            }
            log_refusal(state, project, &host, login.as_str()).await;
            not_allowed(login.as_str(), &host, project, environment)
        }
    })
}

/// Puts a refusal at sign-in in the project's logs, as a router puts its own (decision 0059): this one never
/// reaches a router, as no grant is made for it.
async fn log_refusal<S: Stores>(state: &AppState<S>, project: &Project, host: &str, login: &str) {
    let now = state.clock.now();
    if !state.counted.kept_out.first(now.as_millis(), &project.id.to_string(), host, login) {
        return;
    }
    let line = NewLogLine {
        revision: String::new(),
        process: ACCESS_PROCESS.to_owned(),
        at: now,
        text: format!(
            "refused {login} (GitHub) at {host} as they signed in: the project's policy keeps them out"
        ),
    };
    if let Err(error) = state.logs().record(&project.id, vec![line], now).await {
        tracing::error!(host, login, %error, "a refusal at sign-in was not put in the project's logs");
    }
}

#[cfg(test)]
#[path = "preview_sign_in_tests.rs"]
mod tests;
