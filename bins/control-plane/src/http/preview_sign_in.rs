//! `GET /v1/auth/preview` (decisions 0014 and 0019): a router sends a browser here to sign in to a preview, or
//! to a project's production when the project protects it. The person signs in with GitHub if they have not,
//! the project's own policy decides, and an allowed person's browser goes back with a signed grant that counts
//! only alongside the verifier its router kept, until what GitHub said of them is a refresh window old
//! (decision 0072).

use axum::extract::{Query, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{Html, IntoResponse, Response};
use serde::Deserialize;
use weft_contracts::{ACCESS_PROCESS, PREVIEW_AUTH_PATH, PreviewGrant, SIGN_IN_PATH};
use weft_domain::{
    AccessPolicy, Decision, Environment, GitHubAccount, LocalPath, PreviewLabel, ProductionLabel, Project,
    Visitor, decide, production_host, project_scope,
};

use weft_ports::{DomainStore, NewLogLine};

use super::cookies::{self, SESSION};
use super::join;
use super::pages::{escape, page, query_value};
use crate::state::{AppState, Stores};

#[derive(Deserialize)]
pub(super) struct Ask {
    host: Option<String>,
    path: Option<String>,
    challenge: Option<String>,
    origin: Option<String>,
}

fn refused(status: StatusCode, title: &str, message: &str) -> Response {
    (status, Html(page(title, &format!("<p>{}</p>", escape(message))))).into_response()
}

/// The host, the path to go back to, the router's challenge and the host's origin, if they are a host, a path
/// on it, a digest and that host's own origin.
fn checked(ask: &Ask) -> Option<(String, LocalPath, String, String)> {
    let host = ask.host.as_deref()?.to_ascii_lowercase();
    let path = ask.path.as_deref().and_then(LocalPath::parse).unwrap_or_else(LocalPath::root);
    let challenge = ask.challenge.as_deref().filter(|c| {
        (8..=100).contains(&c.len()) && c.bytes().all(|b| b.is_ascii_alphanumeric() || b == b':' || b == b'_')
    })?;
    let origin = ask.origin.as_deref().filter(|o| is_origin_of(o, &host))?;
    Some((host.clone(), path, challenge.to_owned(), origin.to_owned()))
}

/// Whether `origin` is `host`'s own, over HTTP or HTTPS, on its default port or the one its router answers on.
fn is_origin_of(origin: &str, host: &str) -> bool {
    let rest = origin.strip_prefix("https://").or_else(|| origin.strip_prefix("http://"));
    let Some(port) = rest.and_then(|rest| rest.strip_prefix(host)) else { return false };
    port.is_empty()
        || port.strip_prefix(':').is_some_and(|port| {
            !port.is_empty() && port.bytes().all(|b| b.is_ascii_digit()) && port.parse::<u16>().is_ok()
        })
}

/// The project `host` belongs to, whichever team's it is, and which deployment: a preview on the previews domain, or production
/// on its own host or one of its custom domains. Anything else is none of this control plane's. Scoped hosts are
/// found by their scope (decision 0195), so two teams' projects of the same name stay apart.
async fn project_of<S: Stores>(state: &AppState<S>, host: &str) -> Option<(Project, Environment)> {
    let projects = state.projects();
    if let Some(label) = PreviewLabel::from_host(host, &state.domains.previews) {
        let project = projects.at_scope(&label.scope).await.ok()??;
        if project.name != label.project {
            return None;
        }
        return Some((project, Environment::Preview));
    }
    if let Some(label) = ProductionLabel::from_host(host, &state.domains.platform) {
        let project = projects.at_scope(&label.scope).await.ok()??;
        if project.name == label.project
            && production_host(&project.name, &project_scope(&project.id), &state.domains.platform) == host
        {
            return Some((project, Environment::Production));
        }
        return None;
    }
    let domains = state.custom_domains.all().await.ok()?;
    let (_, id) = domains.into_iter().find(|(domain, _)| domain.to_string() == host)?;
    projects.by_id(&id).await.ok()?.map(|p| (p, Environment::Production))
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
) -> AccessPolicy {
    let mut policy = project.access.clone();
    if policy.github_users.contains(account.login().as_str())
        && !state.accounts().is_named(&project.id, account).await.unwrap_or(false)
    {
        policy.github_users.remove(account.login().as_str());
    }
    policy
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
    let Some((host, path, challenge, origin)) = checked(&ask) else {
        return refused(
            StatusCode::BAD_REQUEST,
            "Not a preview",
            "Open the preview's own address to sign in to it.",
        );
    };
    let Some((project, environment)) = project_of(&state, &host).await else {
        return refused(
            StatusCode::NOT_FOUND,
            "No such preview",
            &format!("{host} is not a preview of this team's projects."),
        );
    };
    if environment == Environment::Production && !project.access.protect_production {
        return refused(
            StatusCode::BAD_REQUEST,
            "Nothing to sign in to",
            &format!("{host} is public: open it directly."),
        );
    }
    let now = state.clock.now();
    let session = match cookies::read(&headers, SESSION, &state.public_url) {
        Some(token) => state.accounts().signed_in(token).await.ok().flatten(),
        None => None,
    };
    // What GitHub said of their organisations and teams counts for one refresh window (decision 0072): past it, the
    // browser goes through GitHub again, which says it afresh, before a grant is signed.
    let here = format!(
        "{SIGN_IN_PATH}?host={}&path={}&challenge={}&origin={}",
        query_value(&host),
        query_value(path.as_str()),
        query_value(&challenge),
        query_value(&origin)
    );
    let Some(session) = session.filter(|session| session.fresh(now)) else {
        let to = format!("/v1/auth/github?next={}", query_value(&here));
        return (StatusCode::SEE_OTHER, [(header::LOCATION, to)]).into_response();
    };
    let account = session.user.account();
    let login = account.login().clone();
    let member = state.accounts().is_member(&project.team, &account).await.unwrap_or(false);
    let policy = policy_for(&state, &project, &account).await;
    let visitor = Visitor::GitHub(session.user.identity(member));
    match decide(&policy, &project.id, environment, &visitor, now) {
        Decision::Allow(_) => {
            let grant = PreviewGrant {
                host,
                project: project.id.to_string(),
                login: login.to_string(),
                github_id: Some(account.id()),
                orgs: session.user.orgs.iter().cloned().collect(),
                teams: session.user.teams.iter().cloned().collect(),
                issued_at: now.as_millis(),
                expires_at: session.refresh_by().as_millis(),
                challenge,
            };
            let token = grant.encode(|json| state.signer.sign(json));
            let to = format!(
                "{origin}{PREVIEW_AUTH_PATH}?grant={}&path={}",
                query_value(&token),
                query_value(path.as_str())
            );
            (StatusCode::SEE_OTHER, [(header::LOCATION, to)]).into_response()
        }
        Decision::Deny(_) | Decision::SignIn => {
            // Its team has asked them: once they say yes they are on it, and back here.
            let asked = state.accounts().invited(&account).await.unwrap_or_default();
            if asked.iter().any(|invitation| invitation.team == project.team) {
                return (StatusCode::SEE_OTHER, [(header::LOCATION, join::before(&here))]).into_response();
            }
            log_refusal(&state, &project, &host, login.as_str()).await;
            not_allowed(login.as_str(), &host, &project, environment)
        }
    }
}

/// Puts a refusal at sign-in in the project's logs, as a router puts its own (decision 0059): this one never
/// reaches a router, as no grant is made for it.
async fn log_refusal<S: Stores>(state: &AppState<S>, project: &Project, host: &str, login: &str) {
    let now = state.clock.now();
    if !state.refusals.first(now.as_millis(), &project.id.to_string(), host, login) {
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
    if let Err(error) = state.logs().record(&project.id, vec![line]).await {
        eprintln!("{host}: refusing {login} was not logged: {error}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ask(host: &str, origin: &str, path: &str) -> Ask {
        Ask {
            host: Some(host.to_owned()),
            path: Some(path.to_owned()),
            challenge: Some("sha256:abcdef0123".to_owned()),
            origin: Some(origin.to_owned()),
        }
    }

    #[test]
    fn sends_a_grant_only_to_the_hosts_own_origin_and_path() {
        let fine =
            ask("main--shop-1757ems0.preview.test", "https://main--shop-1757ems0.preview.test", "/docs");
        assert!(checked(&fine).is_some());
        let other_origin = ask("main--shop-1757ems0.preview.test", "https://evil.test", "/");
        assert!(checked(&other_origin).is_none(), "the grant would go to another host");
        for off_site in ["//evil.test/x", "/\\evil.test/x", "/\t/evil.test/x"] {
            let host = "main--shop-1757ems0.preview.test";
            let asked = ask(host, &format!("https://{host}"), off_site);
            assert_eq!(checked(&asked).map(|c| c.1), Some(LocalPath::root()), "{off_site:?}");
        }
    }

    #[test]
    fn sends_a_grant_back_to_the_port_the_router_answered_on_but_no_other_host() {
        let host = "main--shop-1757ems0.preview.test";
        assert!(checked(&ask(host, "http://main--shop-1757ems0.preview.test:8081", "/")).is_some());
        assert!(checked(&ask(host, "https://main--shop-1757ems0.preview.test:8443", "/")).is_some());
        for bad in [
            "http://evil.test:8081",
            "http://main--shop-1757ems0.preview.test:80x",
            "http://main--shop-1757ems0.preview.test:",
            "http://main--shop-1757ems0.preview.test:99999",
            "http://main--shop-1757ems0.preview.test:8081@evil.test",
            "http://main--shop-1757ems0.preview.test:8081/x",
        ] {
            assert!(checked(&ask(host, bad, "/")).is_none(), "{bad}");
        }
    }
}
