//! `GET /v1/auth/preview` (decision 0014): a router sends a browser here to sign in to a preview. The person
//! signs in with GitHub if they have not, the project's policy decides, and an allowed person's browser goes
//! back to the preview with a signed grant that counts only alongside the verifier its router kept.

use axum::extract::{Query, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{Html, IntoResponse, Response};
use serde::Deserialize;
use weft_contracts::{PREVIEW_AUTH_PATH, PreviewGrant, SIGN_IN_PATH};
use weft_domain::{AccessPolicy, Decision, Environment, PreviewLabel, SESSION_LENGTH, Visitor, decide};

use super::cookies::{self, SESSION};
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

/// The preview host, the path to go back to, the router's challenge and the preview's origin, if they are a
/// preview host on this control plane's previews domain, a path on it, a digest and that host's origin.
fn checked(ask: &Ask, previews_domain: &str) -> Option<(String, PreviewLabel, String, String, String)> {
    let host = ask.host.as_deref()?.to_ascii_lowercase();
    let label = PreviewLabel::from_host(&host, previews_domain)?;
    let path = ask.path.as_deref().filter(|p| p.starts_with('/') && !p.starts_with("//")).unwrap_or("/");
    let challenge = ask.challenge.as_deref().filter(|c| {
        (8..=100).contains(&c.len()) && c.bytes().all(|b| b.is_ascii_alphanumeric() || b == b':' || b == b'_')
    })?;
    let origin = ask
        .origin
        .as_deref()
        .filter(|o| *o == format!("http://{host}") || *o == format!("https://{host}"))?;
    Some((host.clone(), label, path.to_owned(), challenge.to_owned(), origin.to_owned()))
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
    let Some((host, label, path, challenge, origin)) = checked(&ask, &state.domains.previews) else {
        return refused(
            StatusCode::BAD_REQUEST,
            "Not a preview",
            "Open the preview's own address to sign in to it.",
        );
    };
    let Ok(project) = state.projects().get(&state.team, label.project.as_str()).await else {
        return refused(
            StatusCode::NOT_FOUND,
            "No such preview",
            &format!("{host} is not a preview of this team's projects."),
        );
    };
    let session = match cookies::read(&headers, SESSION) {
        Some(token) => state.accounts().signed_in(token).await.ok().flatten(),
        None => None,
    };
    let Some(session) = session else {
        let here = format!(
            "{SIGN_IN_PATH}?host={}&path={}&challenge={}&origin={}",
            query_value(&host),
            query_value(&path),
            query_value(&challenge),
            query_value(&origin)
        );
        let to = format!("/v1/auth/github?next={}", query_value(&here));
        return (StatusCode::SEE_OTHER, [(header::LOCATION, to)]).into_response();
    };
    let login = session.user.login.clone();
    let member = state.accounts().is_member(&state.team, &login).await.unwrap_or(false);
    let now = state.clock.now();
    let visitor = Visitor::GitHub(session.user.identity(member));
    match decide(&AccessPolicy::default(), &project.id, Environment::Preview, &visitor, now) {
        Decision::Allow(_) => {
            let grant = PreviewGrant {
                host,
                project: project.id.to_string(),
                login: login.to_string(),
                orgs: session.user.orgs.iter().cloned().collect(),
                teams: session.user.teams.iter().cloned().collect(),
                issued_at: now.as_millis(),
                expires_at: session.until.min(now.plus(SESSION_LENGTH)).as_millis(),
                challenge,
            };
            let token = grant.encode(|json| state.signer.sign(json));
            let to = format!(
                "{origin}{PREVIEW_AUTH_PATH}?grant={}&path={}",
                query_value(&token),
                query_value(&path)
            );
            (StatusCode::SEE_OTHER, [(header::LOCATION, to)]).into_response()
        }
        Decision::Deny(_) | Decision::SignIn => refused(
            StatusCode::FORBIDDEN,
            "Not allowed",
            &format!(
                "{login} is not allowed to open this preview of {}: its previews are open to the team's members. \
                 A member can add you with `weft members add {login}`.",
                project.name
            ),
        ),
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
    fn takes_only_its_own_previews_and_their_own_origin() {
        let fine = ask("main--shop.preview.test", "https://main--shop.preview.test", "/docs");
        assert!(checked(&fine, "preview.test").is_some());
        let elsewhere = ask("main--shop.evil.test", "https://main--shop.evil.test", "/");
        assert!(checked(&elsewhere, "preview.test").is_none(), "not on the previews domain");
        let other_origin = ask("main--shop.preview.test", "https://evil.test", "/");
        assert!(checked(&other_origin, "preview.test").is_none(), "the grant would go to another host");
        let off_site = ask("main--shop.preview.test", "https://main--shop.preview.test", "//evil.test/x");
        assert_eq!(checked(&off_site, "preview.test").map(|c| c.2), Some("/".to_owned()));
    }
}
