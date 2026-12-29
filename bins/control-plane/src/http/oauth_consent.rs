//! The page where a person lets an MCP client in (decision 0161). The client opens `/oauth/authorize` in their
//! browser; once signed in, they see who asks and where its code goes, and choose what it may do (`oauth_consent_page`,
//! decision 0241). Allowing it is a POST from this page (its `Origin` must be this control plane's:
//! `auth::hold_sessions_to_own_pages`), after which their browser takes a one-minute code back to that client. A client or
//! redirect that does not check out is refused on this page, and nothing is sent anywhere. To let one do everything they can,
//! the person is confirmed at GitHub first (`asked_at_github`): a browser's session is not enough for that.

use axum::extract::{RawQuery, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use serde::{Deserialize, Serialize};
use weft_application::AccountError;
use weft_domain::asked_at_github::AskedFor;
use weft_domain::oauth::{
    self, Allowed, Authorization, AuthorizationAsk, AuthorizeRefused, ClientAsked, IssuedCode, Redirect,
};
use weft_domain::{ClientAccess, GitHubAccount, Project, READ_SCOPE, SignedIn, TeamId, Timestamp};

use super::cli_login::session;
use super::join;
use super::oauth::{AUTHORIZE_PATH, issuer, resource};
use super::oauth_consent_page::{Asked, Unsaid, chosen};
use super::pages::{escape, form_field, page, query_value};
use super::{asked_at_github, codes};
use crate::errors::because;
use crate::state::{AppState, Stores};

/// The fields an authorization is asked with, each named as OAuth names it, in the order the form repeats them.
const FIELDS: [&str; 8] = [
    "response_type",
    "client_id",
    "redirect_uri",
    "code_challenge",
    "code_challenge_method",
    "state",
    "resource",
    "scope",
];

/// What `fields` (a query, or the form that repeats it) asks for, checked.
fn asked<S: Stores>(state: &AppState<S>, fields: &str) -> Result<Authorization, Response> {
    let values: Vec<Option<String>> = FIELDS.iter().map(|name| form_field(fields, name)).collect();
    let at = |i: usize| values.get(i).and_then(Option::as_deref);
    let ask = AuthorizationAsk {
        response_type: at(0),
        client_id: at(1),
        redirect_uri: at(2),
        code_challenge: at(3),
        code_challenge_method: at(4),
        state: at(5),
        resource: at(6),
        scope: at(7),
    };
    let allowed = super::oauth::resources(state);
    let allowed_refs: Vec<&str> = allowed.iter().map(String::as_str).collect();
    oauth::authorize(&ask, &allowed_refs, issuer(state)).map_err(|refused| match refused {
        AuthorizeRefused::Shown(why) => {
            let body = format!("<p>{}</p><p>Nothing was sent to the program.</p>", escape(&why.to_string()));
            (StatusCode::BAD_REQUEST, page("This sign-in cannot go on", &body)).into_response()
        }
        AuthorizeRefused::Sent { to } => see_other(&to),
    })
}

fn see_other(to: &str) -> Response {
    (StatusCode::SEE_OTHER, [(header::LOCATION, to)]).into_response()
}

/// `GET /oauth/authorize?…`: sign in first if needed, then ask the person whether to let the client in.
pub(super) async fn ask<S: Stores>(
    State(state): State<AppState<S>>,
    headers: HeaderMap,
    RawQuery(query): RawQuery,
) -> Response {
    let query = query.unwrap_or_default();
    let authorization = match asked(&state, &query) {
        Ok(authorization) => authorization,
        Err(refused) => return refused,
    };
    // Only what was checked rides through GitHub, in a cookie a browser keeps up to 4096 bytes: whatever else the client
    // put in its query stays behind.
    let again: Vec<String> = fields(&state, &authorization)
        .iter()
        .map(|(name, value)| format!("{name}={}", query_value(value)))
        .collect();
    let here = format!("{AUTHORIZE_PATH}?{}", again.join("&"));
    let signed_in = match session(&state, &headers).await {
        Ok(Some(signed_in)) => signed_in,
        Ok(None) => return see_other(&format!("/v1/auth/github?next={}", query_value(&here))),
        Err(error) => return failed(&error),
    };
    if let Some(first) = join::asked_first(&state, &signed_in.user, &here).await {
        return first;
    }
    // On no team, there is nothing to choose among: answering the page says so to the client.
    let projects = match state.accounts().team_of(&signed_in.user).await {
        Ok(Some(on)) => match state.projects().list(&on.team).await {
            Ok(projects) => projects,
            Err(error) => return failed(&error),
        },
        Ok(None) | Err(AccountError::TooNew(_) | AccountError::Invited(_)) => Vec::new(),
        Err(error) => return failed(&error),
    };
    consent(&state, &authorization, &signed_in, &projects, None)
}

/// The authorization as checked, field by field, as the consent form repeats it and a sign-in comes back to it.
fn fields<S: Stores>(state: &AppState<S>, authorization: &Authorization) -> Vec<(&'static str, String)> {
    [
        ("response_type", "code".to_owned()),
        ("client_id", authorization.client.id()),
        ("redirect_uri", authorization.redirect.as_str().to_owned()),
        ("code_challenge", authorization.challenge.clone()),
        ("code_challenge_method", "S256".to_owned()),
        ("state", authorization.state.clone().unwrap_or_default()),
        ("resource", resource(state)),
        ("scope", if authorization.asks_to_read { READ_SCOPE.to_owned() } else { String::new() }),
    ]
    .into_iter()
    .filter(|(_, value)| !value.is_empty())
    .collect()
}

/// The page that asks, with the form that repeats the authorization for the POST. Its policy lets that form send the
/// browser on to the client alone.
fn consent<S: Stores>(
    state: &AppState<S>,
    authorization: &Authorization,
    signed_in: &SignedIn,
    projects: &[Project],
    unsaid: Option<Unsaid>,
) -> Response {
    let hidden: String = fields(state, authorization)
        .iter()
        .map(|(name, value)| format!("<input type=\"hidden\" name=\"{name}\" value=\"{}\">", escape(value)))
        .collect();
    let login = signed_in.user.login.as_str();
    let asked = Asked { authorization, hidden: &hidden, login, projects, unsaid };
    let status = if unsaid.is_some() { StatusCode::UNPROCESSABLE_ENTITY } else { StatusCode::OK };
    let shown = page(&asked.title(), &asked.body()).sending_forms_to(authorization.redirect.origins());
    (status, shown).into_response()
}

/// `POST /oauth/authorize`: the person's answer, from this control plane's own page. Allowed to read, the browser takes a
/// code for the member and the team they act for back to the client; allowed everything, it goes on to GitHub first;
/// denied, or not a member, OAuth's `access_denied`.
pub(super) async fn answer<S: Stores>(
    State(state): State<AppState<S>>,
    headers: HeaderMap,
    body: String,
) -> Response {
    let authorization = match asked(&state, &body) {
        Ok(authorization) => authorization,
        Err(refused) => return refused,
    };
    let signed_in = match session(&state, &headers).await {
        Ok(Some(signed_in)) => signed_in,
        Ok(None) => {
            let why = "<p>Sign the program in again from the start.</p>";
            return (StatusCode::UNAUTHORIZED, page("Not signed in", why)).into_response();
        }
        Err(error) => return failed(&error),
    };
    if form_field(&body, "decision").as_deref() != Some("allow") {
        return see_other(&authorization.error_back("access_denied", "the person did not let it in"));
    }
    let user = &signed_in.user;
    let team = match state.accounts().team_of(user).await {
        Ok(Some(on)) => on.team,
        Ok(None) => {
            let why = format!("{} is not a member of a team on this control plane", user.login);
            return see_other(&authorization.error_back("access_denied", &why));
        }
        Err(no_team @ (AccountError::TooNew(_) | AccountError::Invited(_))) => {
            return see_other(&authorization.error_back("access_denied", &no_team.to_string()));
        }
        Err(error) => return failed(&error),
    };
    let projects = match state.projects().list(&team).await {
        Ok(projects) => projects,
        Err(error) => return failed(&error),
    };
    // The page again, for whoever said nothing of what it may do, more than a client there may be let do, or ticked no
    // project: never the most it could mean.
    let access = match chosen(&body, &projects, &authorization.redirect) {
        Ok(access) => access,
        Err(unsaid) => return consent(&state, &authorization, &signed_in, &projects, Some(unsaid)),
    };
    let account = user.account();
    if access == ClientAccess::Full {
        let asked = ClientAsked::new(&authorization, resource(&state), &access);
        return asked_at_github::send(&state, AskedFor::Client(asked), &account, &team);
    }
    let by = Allowed { person: &account, team: team.as_str(), access: &access };
    let code = IssuedCode::new(&authorization, by, state.clock.now(), state.ids.next("code"));
    let mut answer = see_other(&authorization.code_back(&codes::MCP.seal(&state, &code)));
    answer.headers_mut().insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    answer
}

/// `asked` as it was on the page, checked again as it was there.
fn again<S: Stores>(state: &AppState<S>, asked: &ClientAsked) -> Option<(Authorization, ClientAccess)> {
    let allowed = super::oauth::resources(state);
    asked.again(&allowed.iter().map(String::as_str).collect::<Vec<_>>(), issuer(state))
}

/// What a client is handed once GitHub confirmed who let it in: its code, and its own `state`.
#[derive(Serialize, Deserialize)]
pub(super) struct Handed {
    code: IssuedCode,
    state: Option<String>,
}

impl Handed {
    /// The address that hands it over. It is for a redirect alone, never for a page.
    pub(super) fn to<S: Stores>(&self, state: &AppState<S>) -> Option<String> {
        let code = codes::MCP.seal(state, &self.code);
        let to = Redirect::parse(&self.code.redirect)?;
        Some(to.answered(&[("code", &code)], issuer(state), self.state.as_deref()))
    }
}

/// `account`, whom GitHub named at `now` as who let the client in: what the client is handed, for `team`.
pub(super) fn confirmed<S: Stores>(
    state: &AppState<S>,
    asked: &ClientAsked,
    account: &GitHubAccount,
    team: &TeamId,
    now: Timestamp,
) -> Result<Handed, Response> {
    let Some((authorization, access)) = again(state, asked) else {
        let why =
            "<p>This control plane no longer lets that program in.</p><p>Start again from the program.</p>";
        return Err((StatusCode::BAD_REQUEST, page("This sign-in cannot go on", why)).into_response());
    };
    let by = Allowed { person: account, team: team.as_str(), access: &access };
    let code = IssuedCode::new(&authorization, by, now, state.ids.next("code"));
    Ok(Handed { code, state: authorization.state })
}

/// Where the browser tells the client that `account`, who let it in, has left the team since.
pub(super) fn no_longer_a_member<S: Stores>(
    state: &AppState<S>,
    asked: &ClientAsked,
    account: &GitHubAccount,
) -> Option<String> {
    let (authorization, _) = again(state, asked)?;
    let why = format!("{} is no longer a member of this team", account.login());
    Some(authorization.error_back("access_denied", &why))
}

fn failed(error: &impl std::fmt::Display) -> Response {
    let why = format!("<p>{}</p>", escape(&error.to_string()));
    because(error, (StatusCode::SERVICE_UNAVAILABLE, page("Sign-in failed", &why)))
}
