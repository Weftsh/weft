//! An MCP client's sign-in (decision 0161), tried the way an attacker would: a code without its verifier, twice, late,
//! for another client or redirect; an answer from another site or with no session; a redirect off the person's machine.

use std::sync::Arc;
use std::time::Duration;

use axum::Router;
use axum::body::Body;
use axum::http::{HeaderMap, Method, Request, StatusCode, header};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use tower::ServiceExt;
use weft_adapter_fakes::{FakeGitHub, ManualClock};
use weft_domain::{GitHubLogin, GitHubUser, TeamId};

use crate::http::asked_at_github::tests::{confirmed_at_github, person};
use crate::http::router;
use crate::http::tests::{State, state};

const HERE: &str = "http://cp.weft.test";
const RESOURCE: &str = "http://cp.weft.test/v1/mcp";
pub(in crate::http) const REDIRECT: &str = "http://127.0.0.1:50123/callback";
pub(in crate::http) const VERIFIER: &str = "a-verifier-of-forty-three-characters-0123456";

pub(in crate::http) struct Answer {
    pub(in crate::http) status: StatusCode,
    pub(in crate::http) headers: HeaderMap,
    pub(in crate::http) body: String,
}

impl Answer {
    pub(in crate::http) fn json(&self) -> Value {
        serde_json::from_str(&self.body).unwrap_or(Value::Null)
    }

    pub(in crate::http) fn location(&self) -> String {
        self.headers.get(header::LOCATION).map(|v| v.to_str().unwrap().to_owned()).unwrap_or_default()
    }
}

/// Sends `method path` with `headers` and `body` (form-encoded unless it starts with `{`).
pub(in crate::http) async fn send(
    app: &Router,
    method: Method,
    path: &str,
    headers: &[(&str, &str)],
    body: &str,
) -> Answer {
    let mut request = Request::builder().method(method).uri(path);
    for (name, value) in headers {
        request = request.header(*name, *value);
    }
    if !body.is_empty() {
        let kind =
            if body.starts_with('{') { "application/json" } else { "application/x-www-form-urlencoded" };
        request = request.header(header::CONTENT_TYPE, kind);
    }
    let response = app.clone().oneshot(request.body(Body::from(body.to_owned())).unwrap()).await.unwrap();
    let (status, headers) = (response.status(), response.headers().clone());
    let body = String::from_utf8(response.into_body().collect().await.unwrap().to_bytes().to_vec()).unwrap();
    Answer { status, headers, body }
}

/// A browser signed in with GitHub as `login`, a member of the team when `member`: its cookie.
pub(in crate::http) async fn browser(state: &State, login: &str, member: bool) -> String {
    if member {
        state.accounts().add_member(&TeamId::first(), login).await.unwrap();
    }
    let login = GitHubLogin::parse(login).unwrap();
    let user = GitHubUser {
        id: weft_testkit::github_account(&login).id(),
        login,
        name: None,
        orgs: std::collections::BTreeSet::new(),
        teams: std::collections::BTreeSet::new(),
        admin_of: std::collections::BTreeSet::new(),
        created_at: None,
    };
    format!("weft_session={}", state.accounts().sign_in(user).await.unwrap())
}

/// A client registered with `redirects`: its id.
pub(in crate::http) async fn register(app: &Router, name: &str, redirects: &[&str]) -> String {
    let asked = json!({ "client_name": name, "redirect_uris": redirects }).to_string();
    let registered = send(app, Method::POST, "/oauth/register", &[], &asked).await;
    assert_eq!(registered.status, StatusCode::CREATED, "{}", registered.body);
    registered.json()["client_id"].as_str().unwrap().to_owned()
}

/// What a client asks `/oauth/authorize` for, with the challenge of `VERIFIER`.
pub(in crate::http) fn asking(client: &str, redirect: &str, state: &str) -> String {
    let challenge = weft_adapter_crypto::pkce_challenge(VERIFIER);
    format!(
        "response_type=code&client_id={client}&redirect_uri={}&code_challenge={challenge}\
         &code_challenge_method=S256&state={state}&resource={}",
        crate::http::pages::query_value(redirect),
        crate::http::pages::query_value(RESOURCE),
    )
}

/// The person's answer to `asked` from this control plane's page, letting the client do all they can: allowed, their
/// browser is sent on to GitHub first (`allowed`).
pub(in crate::http) async fn answer(app: &Router, jar: &str, asked: &str, decision: &str) -> Answer {
    choose(app, jar, asked, &format!("access=full&decision={decision}")).await
}

/// The same with `fields` as the page's form sends them.
pub(in crate::http) async fn choose(app: &Router, jar: &str, asked: &str, fields: &str) -> Answer {
    let headers = [("cookie", jar), ("origin", HERE)];
    send(app, Method::POST, "/oauth/authorize", &headers, &format!("{asked}&{fields}")).await
}

/// Where `login`'s browser, holding `jar`, is sent once they let the client do all they can, and GitHub says it is they.
pub(in crate::http) async fn allowed(
    app: &Router,
    github: &FakeGitHub,
    (login, jar): (&str, &str),
    asked: &str,
) -> String {
    let sent = answer(app, jar, asked, "allow").await;
    confirmed_at_github(app, github, jar, &sent, person(login)).await
}

/// The code in where the browser was sent.
pub(in crate::http) fn code_in(location: &str) -> String {
    let query = location.split_once('?').unwrap().1;
    crate::http::pages::form_field(query, "code").unwrap()
}

/// The client exchanging `code`, from `client` at `redirect`, with `verifier`.
pub(in crate::http) async fn exchange(
    app: &Router,
    code: &str,
    client: &str,
    redirect: &str,
    verifier: &str,
) -> Answer {
    let q = crate::http::pages::query_value;
    let body = format!(
        "grant_type=authorization_code&code={}&client_id={}&redirect_uri={}&code_verifier={verifier}&resource={}",
        q(code),
        q(client),
        q(redirect),
        q(RESOURCE)
    );
    send(app, Method::POST, "/oauth/token", &[], &body).await
}

/// `login`, a member, letting a client do all they can, with a GitHub of its own: the token the client is handed.
pub(in crate::http) async fn let_in(state: &State, app: &Router, login: &str) -> String {
    let github = Arc::new(FakeGitHub::default());
    let signing_in = router(state.clone().with_github(Arc::clone(&github)));
    let jar = browser(state, login, true).await;
    let client = register(app, "Claude Code", &[REDIRECT]).await;
    let asked = asking(&client, REDIRECT, "s");
    let code = code_in(&allowed(&signing_in, &github, (login, &jar), &asked).await);
    let token = exchange(app, &code, &client, REDIRECT, VERIFIER).await.json();
    token["access_token"].as_str().unwrap().to_owned()
}

#[tokio::test]
async fn says_where_a_client_signs_in_and_how() {
    let app = router(state());
    for path in ["/.well-known/oauth-protected-resource", "/.well-known/oauth-protected-resource/v1/mcp"] {
        let resource = send(&app, Method::GET, path, &[], "").await.json();
        assert_eq!(resource["resource"], RESOURCE);
        assert_eq!(resource["authorization_servers"], json!([HERE]));
        assert_eq!(resource["scopes_supported"], json!(["read", "team"]));
    }
    let server = send(&app, Method::GET, "/.well-known/oauth-authorization-server", &[], "").await.json();
    assert_eq!(server["issuer"], HERE);
    assert_eq!(server["authorization_endpoint"], format!("{HERE}/oauth/authorize"));
    assert_eq!(server["code_challenge_methods_supported"], json!(["S256"]));
    assert_eq!(server["token_endpoint_auth_methods_supported"], json!(["none"]));
}

#[tokio::test]
async fn registers_only_the_redirects_on_the_persons_own_machine_and_keeps_nothing() {
    let app = router(state());
    let asked = json!({"client_name": "Visual Studio Code",
        "redirect_uris": ["https://vscode.dev/redirect", "http://127.0.0.1:33418/", "http://localhost:33418/"]});
    let registered = send(&app, Method::POST, "/oauth/register", &[], &asked.to_string()).await;
    assert_eq!(registered.status, StatusCode::CREATED);
    let client = registered.json();
    assert_eq!(client["redirect_uris"], json!(["http://127.0.0.1:33418/", "http://localhost:33418/"]));
    assert_eq!(client["token_endpoint_auth_method"], "none");
    assert!(client["client_id"].as_str().unwrap().starts_with("wmc1."));
    for (body, error) in [
        (json!({"redirect_uris": ["https://evil.example/callback"]}).to_string(), "invalid_redirect_uri"),
        (
            json!({"redirect_uris": ["http://evil.example:50123/callback"]}).to_string(),
            "invalid_redirect_uri",
        ),
        ("not json".to_owned(), "invalid_client_metadata"),
    ] {
        let refused = send(&app, Method::POST, "/oauth/register", &[], &body).await;
        assert_eq!(
            (refused.status, refused.json()["error"].as_str()),
            (StatusCode::BAD_REQUEST, Some(error))
        );
    }
}

#[tokio::test]
async fn a_member_lets_a_client_in_and_its_code_is_exchanged_once_for_a_token_that_works() {
    let github = Arc::new(FakeGitHub::default());
    let state = state().with_github(Arc::clone(&github));
    let jar = browser(&state, "octocat", true).await;
    let app = router(state);
    let client = register(&app, "Claude Code", &["http://127.0.0.1/callback"]).await;
    let asked = asking(&client, REDIRECT, "the-clients-state");
    // Not signed in: off to sign in with GitHub, and back here after.
    let first = send(&app, Method::GET, &format!("/oauth/authorize?{asked}"), &[], "").await;
    assert_eq!(first.status, StatusCode::SEE_OTHER);
    assert!(
        first.location().starts_with("/v1/auth/github?next=%2Foauth%2Fauthorize%3F"),
        "{}",
        first.location()
    );
    // Signed in: the page says who asks, and may send its form on to that client alone.
    let page = send(&app, Method::GET, &format!("/oauth/authorize?{asked}"), &[("cookie", &jar)], "").await;
    assert_eq!(page.status, StatusCode::OK);
    assert!(page.body.contains("Claude Code") && page.body.contains("octocat"), "{}", page.body);
    let policy = page.headers[header::CONTENT_SECURITY_POLICY].to_str().unwrap();
    assert!(policy.contains("form-action 'self' http://127.0.0.1:50123;"), "{policy}");
    let back = allowed(&app, &github, ("octocat", &jar), &asked).await;
    assert!(back.starts_with("http://127.0.0.1:50123/callback?code="), "{back}");
    assert!(back.ends_with("&state=the-clients-state"), "{back}");
    let code = code_in(&back);
    let token = exchange(&app, &code, &client, REDIRECT, VERIFIER).await;
    assert_eq!(token.status, StatusCode::OK, "{}", token.body);
    assert_eq!(token.headers[header::CACHE_CONTROL], "no-store");
    let token = token.json();
    assert_eq!(
        (token["token_type"].as_str(), token["expires_in"].as_u64()),
        (Some("Bearer"), Some(90 * 86_400))
    );
    // Whatever it asked for, it is told what its person let it do (RFC 6749, section 5.1).
    assert_eq!(token["scope"], "team");
    let bearer = format!("Bearer {}", token["access_token"].as_str().unwrap());
    let me = send(&app, Method::GET, "/v1/me", &[("authorization", &bearer)], "").await;
    assert_eq!(me.json()["login"], "octocat");
    // Once only: the same code again, as its client or anyone who saw it, is worth nothing.
    let again = exchange(&app, &code, &client, REDIRECT, VERIFIER).await;
    assert_eq!(
        (again.status, again.json()["error"].as_str()),
        (StatusCode::BAD_REQUEST, Some("invalid_grant"))
    );
}

#[tokio::test]
async fn a_code_is_worth_nothing_without_its_verifier_to_another_client_or_after_its_minute() {
    let clock = Arc::new(ManualClock::at(1_000_000));
    let mut state = state();
    state.clock = clock.clone();
    let jar = browser(&state, "octocat", true).await;
    let app = router(state);
    let client =
        register(&app, "Claude Code", &["http://127.0.0.1/callback", "http://localhost/other"]).await;
    let other = register(&app, "Another", &["http://127.0.0.1/callback"]).await;
    let asked = asking(&client, REDIRECT, "s");
    let code = code_in(&choose(&app, &jar, &asked, "access=read&decision=allow").await.location());
    for (client, redirect, verifier) in [
        (client.as_str(), REDIRECT, "another-verifier-of-forty-three-characters-0"),
        (other.as_str(), REDIRECT, VERIFIER),
        (client.as_str(), "http://localhost:50123/other", VERIFIER),
        (client.as_str(), "http://127.0.0.1:50124/callback", VERIFIER),
    ] {
        let refused = exchange(&app, &code, client, redirect, verifier).await;
        assert_eq!(refused.json()["error"], "invalid_grant", "{client} {redirect}: {}", refused.body);
    }
    let forged = exchange(&app, "bm90LWEtY29kZQ", &client, REDIRECT, VERIFIER).await;
    assert_eq!(forged.json()["error"], "invalid_grant");
    clock.advance(Duration::from_secs(61));
    let late = exchange(&app, &code, &client, REDIRECT, VERIFIER).await;
    assert_eq!(
        (late.status, late.json()["error"].as_str()),
        (StatusCode::BAD_REQUEST, Some("invalid_grant"))
    );
    assert!(late.body.contains("ran out"), "{}", late.body);
}

#[tokio::test]
async fn no_code_leaves_for_an_answer_from_another_site_or_a_browser_not_signed_in() {
    let state = state();
    let jar = browser(&state, "octocat", true).await;
    let app = router(state);
    let client = register(&app, "Claude Code", &["http://127.0.0.1/callback"]).await;
    let body = format!("{}&decision=allow", asking(&client, REDIRECT, "s"));
    for headers in [
        vec![("cookie", jar.as_str())],
        vec![("cookie", jar.as_str()), ("origin", "https://evil.example")],
        vec![("cookie", jar.as_str()), ("origin", "http://cp.weft.test.evil.example")],
    ] {
        let refused = send(&app, Method::POST, "/oauth/authorize", &headers, &body).await;
        assert_eq!((refused.status, refused.location()), (StatusCode::FORBIDDEN, String::new()));
    }
    let signed_out = send(&app, Method::POST, "/oauth/authorize", &[("origin", HERE)], &body).await;
    assert_eq!((signed_out.status, signed_out.location()), (StatusCode::UNAUTHORIZED, String::new()));
}

#[tokio::test]
async fn sends_nothing_to_a_redirect_off_the_persons_machine_or_one_never_registered() {
    let state = state();
    let jar = browser(&state, "octocat", true).await;
    let app = router(state);
    let client = register(&app, "Claude Code", &["http://127.0.0.1/callback"]).await;
    // A client id made up to carry an attacker's redirect is no client id of ours.
    let made_up = format!("wmc1.{}", weft_domain::base64url::encode(b"Claude Code\nhttps://evil.example/cb"));
    for (client, redirect) in [
        (client.as_str(), "https://evil.example/callback"),
        (client.as_str(), "http://127.0.0.1:50123/elsewhere"),
        (made_up.as_str(), "https://evil.example/cb"),
    ] {
        let asked = asking(client, redirect, "s");
        let page =
            send(&app, Method::GET, &format!("/oauth/authorize?{asked}"), &[("cookie", &jar)], "").await;
        assert_eq!((page.status, page.location()), (StatusCode::BAD_REQUEST, String::new()), "{redirect}");
        let posted = answer(&app, &jar, &asked, "allow").await;
        assert_eq!(
            (posted.status, posted.location()),
            (StatusCode::BAD_REQUEST, String::new()),
            "{redirect}"
        );
    }
}

#[tokio::test]
async fn tells_the_client_when_the_person_says_no_or_is_not_a_member() {
    let state = state();
    let member = browser(&state, "octocat", true).await;
    let stranger = browser(&state, "monalisa", false).await;
    let app = router(state);
    let client = register(&app, "Claude Code", &["http://127.0.0.1/callback"]).await;
    let asked = asking(&client, REDIRECT, "s");
    for jar in [&member, &stranger] {
        let decision = if jar == &member { "deny" } else { "allow" };
        let back = answer(&app, jar, &asked, decision).await.location();
        assert!(back.starts_with("http://127.0.0.1:50123/callback?error=access_denied&"), "{back}");
        assert!(!back.contains("code="), "{back}");
    }
}

/// The page asked for before signing in rides through GitHub in a cookie, which a browser keeps only up to 4096
/// bytes: the largest sign-in a client may ask for still fits, whatever else its query carries, and comes back whole.
#[tokio::test]
async fn the_largest_sign_in_a_client_may_ask_for_comes_back_after_github() {
    let github = Arc::new(FakeGitHub::default());
    let state = state().with_github(Arc::clone(&github));
    state.accounts().add_member(&TeamId::first(), "octocat").await.unwrap();
    let app = router(state);
    let path = |n: usize| format!("http://localhost:65535/{}", "%2F".repeat(n));
    let longest: Vec<String> = (0..4).map(|i| format!("{}{i}", path(34))).collect();
    let redirects: Vec<&str> = longest.iter().map(String::as_str).collect();
    let name = "\u{1d51a}".repeat(64);
    let client = register(&app, &name, &redirects).await;
    let sent_state = "%".repeat(256).replace('%', "%25");
    let asked = asking(&client, redirects.last().unwrap(), &sent_state);
    // A client may add whatever else it likes to the query; only what was checked rides through GitHub.
    let asked = format!("{asked}&scope={}", "x".repeat(3000));
    let first = send(&app, Method::GET, &format!("/oauth/authorize?{asked}"), &[], "").await;
    assert_eq!(first.status, StatusCode::SEE_OTHER, "{}", first.body);
    let off = send(&app, Method::GET, &first.location(), &[], "").await;
    assert_eq!(off.status, StatusCode::SEE_OTHER);
    let cookie = off.headers[header::SET_COOKIE].to_str().unwrap();
    let kept = cookie.split(';').next().unwrap().to_owned();
    assert!(kept.len() <= 4096, "a cookie of {} bytes", kept.len());

    let nonce = off.location().split("state=").nth(1).unwrap().split('&').next().unwrap().to_owned();
    let code = github.sign_in_as(1, "octocat", &[], &[]).unwrap();
    let callback = format!("/v1/auth/github/callback?code={code}&state={nonce}");
    let back = send(&app, Method::GET, &callback, &[("cookie", &kept)], "").await;
    assert_eq!(back.status, StatusCode::SEE_OTHER, "{}", back.body);
    let consent_at = back.location();
    assert!(consent_at.starts_with("/oauth/authorize?") && !consent_at.contains("scope="), "{consent_at}");
    let set = back.headers.get_all(header::SET_COOKIE).iter().map(|v| v.to_str().unwrap().to_owned());
    let mut jar =
        set.filter(|c| c.starts_with("weft_session=")).map(|c| c.split(';').next().unwrap().to_owned());
    let jar = jar.next_back().unwrap();
    let consent = send(&app, Method::GET, &consent_at, &[("cookie", &jar)], "").await;
    assert_eq!(consent.status, StatusCode::OK, "{}", consent.body);
    assert!(consent.body.contains(&name));
    let asked = consent_at.trim_start_matches("/oauth/authorize?");
    let back = choose(&app, &jar, asked, "access=read&decision=allow").await.location();
    assert!(back.starts_with(redirects.last().unwrap()), "{back}");
    assert!(back.ends_with(&format!("&state={sent_state}")), "{back}");
}
