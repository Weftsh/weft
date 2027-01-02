//! The sign-in pages, tried the way an attacker would (decision 0013).

use std::sync::Arc;

use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use http_body_util::BodyExt;
use tower::ServiceExt;
use weft_adapter_fakes::{
    FakeGitHub, ManualClock, MemoryAccounts, MemoryActivity, MemoryBypass, MemoryDeployments, MemoryDomains,
    MemoryEnv, MemoryJobs, MemoryLogs, MemoryProjects, MemoryServers, SequentialIds, TestSealer,
};
use weft_reach::Trust;

use super::reused_login_tests::{form, signing_in, signs_in_from};
use crate::config::Config;
use crate::http::router;
use crate::state::{AppState, InMemory};

pub(super) fn state() -> AppState<InMemory> {
    let config = Config {
        listen: "127.0.0.1:0".parse().unwrap(),
        platform_domain: "weft.test".to_owned(),
        previews_domain: "preview.test".to_owned(),
        token: "t".repeat(32),
        agent_token: None,
        database_url: None,
        secret_key: None,
        github_webhook_secret: None,
        public_url: "https://cp.weft.test".to_owned(),
        mcp_url: None,
        github_app: None,
        weft_app: None,
        releases_url: "https://releases.weft.test".to_owned(),
        release_version: "0.1.0".to_owned(),
        freeze_previews_after: Some(900),
        posthog: None,
        environment: "production",
        github_token: None,
        dashboard_dir: None,
        cloud_apis: crate::config::CloudApis::default(),
        vercel_api: None,
        open_sign_up: false,
        private_buckets: false,
        private_ssh: false,
        stripe: None,
        web_risk: None,
        preview_wildcard: true,
        demo: false,
        reviewer: None,
        abuse: Default::default(),
        github_urls: crate::config::GitHubUrls::github_com(),
    };
    let (projects, env, activity): (MemoryProjects, MemoryEnv, MemoryActivity) = Default::default();
    let servers = MemoryServers::beside(&activity);
    let marketplace = weft_adapter_fakes::MemoryMarketplace::beside(&projects, &env, &activity, &servers);
    let stores = (
        projects,
        MemoryDeployments::default(),
        MemoryJobs::default(),
        servers,
        env,
        MemoryLogs::default(),
        MemoryDomains::default(),
        MemoryBypass::default(),
        MemoryAccounts::default(),
        weft_adapter_fakes::MemoryClouds::default(),
        activity,
        weft_adapter_fakes::MemoryIdempotency::default(),
        weft_adapter_fakes::MemoryStorage::default(),
        weft_adapter_fakes::MemoryMetrics::default(),
        weft_adapter_fakes::MemoryUptime::default(),
        weft_adapter_fakes::MemoryBackgroundJobs::default(),
        weft_adapter_fakes::MemoryRollouts::default(),
        weft_adapter_fakes::MemoryDiskWrites::default(),
        weft_adapter_fakes::MemoryBilling::default(),
        weft_adapter_fakes::MemoryAllowances::default(),
        weft_adapter_fakes::MemoryAbuse::default(),
        weft_adapter_fakes::MemoryUploads::default(),
        weft_adapter_fakes::MemoryAppStates::default(),
        weft_adapter_fakes::MemoryNetworks::default(),
        marketplace,
        weft_adapter_fakes::MemoryShareLinks::default(),
        weft_adapter_fakes::MemoryAppKeys::default(),
        weft_adapter_fakes::MemoryReferrals::default(),
        weft_adapter_fakes::MemoryHygiene::default(),
        weft_adapter_fakes::MemoryWebhooks::default(),
    );
    let (ids, clock) = (SequentialIds::default(), ManualClock::at(1));
    AppState::new(stores, ids, clock, TestSealer::default(), &config, &Trust::default())
}

pub(super) async fn send(
    state: &AppState<InMemory>,
    request: Request<Body>,
) -> (StatusCode, Option<String>, Vec<String>, String) {
    let response = router(state.clone()).oneshot(request).await.unwrap();
    let status = response.status();
    let location = response.headers().get(header::LOCATION).map(|v| v.to_str().unwrap().to_owned());
    let cookies = response
        .headers()
        .get_all(header::SET_COOKIE)
        .iter()
        .map(|v| v.to_str().unwrap().to_owned())
        .collect();
    let body = String::from_utf8(response.into_body().collect().await.unwrap().to_bytes().to_vec()).unwrap();
    (status, location, cookies, body)
}

pub(super) fn get(path: &str) -> Request<Body> {
    Request::builder().uri(path).body(Body::empty()).unwrap()
}

#[tokio::test]
async fn says_sign_in_is_off_when_no_github_app_is_set() {
    let (status, _, _, body) = send(&state(), get("/v1/auth/github")).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert!(body.contains("WEFT_GITHUB_CLIENT_ID"), "{body}");
}

#[tokio::test]
async fn hands_no_token_to_a_post_without_a_session() {
    let state = state().with_github(Arc::new(FakeGitHub::default()));
    let request = Request::builder()
        .method("POST")
        .uri("/v1/auth/cli")
        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
        .body(Body::from("port=50123&state=abcdef0123456789abcd"))
        .unwrap();
    let (status, location, _, _) = send(&state, request).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(location, None, "nothing goes back to the CLI");
}

#[tokio::test]
async fn hands_no_token_for_a_session_cookie_it_never_issued() {
    let state = state().with_github(Arc::new(FakeGitHub::default()));
    let request = Request::builder()
        .method("POST")
        .uri("/v1/auth/cli")
        .header(header::COOKIE, "__Host-weft_session=wbt_test_token_000099")
        .header(header::ORIGIN, "https://cp.weft.test")
        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
        .body(Body::from("port=50123&state=abcdef0123456789abcd"))
        .unwrap();
    assert_eq!(send(&state, request).await.0, StatusCode::UNAUTHORIZED);
}

/// An app on a host beside the control plane's is no other site to a browser, so the session cookie goes with a form
/// it sends: what it is after is a token of the person's own, sent to a port it listens on.
#[tokio::test]
async fn hands_no_token_to_a_form_an_app_on_the_same_site_sends() {
    let github = Arc::new(FakeGitHub::default());
    let state = state().with_github(Arc::clone(&github));
    state.accounts().add_member(&weft_domain::TeamId::first(), "octocat").await.unwrap();
    let jar = format!("__Host-weft_session={}", sign_in_again(&state, &github, None).await);
    let asks = "port=50123&state=abcdef0123456789abcd";
    let forged = form("/v1/auth/cli", &jar, "https://shop.weft.test", asks);
    let (status, location, _, _) = send(&state, forged).await;
    assert_eq!((status, location), (StatusCode::FORBIDDEN, None));
    let own = form("/v1/auth/cli", &jar, "https://cp.weft.test", asks);
    let (status, location, cookies, _) = send(&state, own).await;
    assert_eq!((status, location), (StatusCode::OK, None), "the page's own button goes on to GitHub");
    assert!(cookies[0].starts_with("__Host-weft_asked_") && cookies[0].contains("Secure"), "{cookies:?}");
}

#[tokio::test]
async fn keeps_its_cookies_secure_http_only_and_same_site() {
    let state = state().with_github(Arc::new(FakeGitHub::default()));
    let (status, location, cookies, _) = send(&state, get("/v1/auth/github?next=/v1/auth/signed-in")).await;
    assert_eq!(status, StatusCode::SEE_OTHER);
    assert!(location.unwrap().starts_with("https://github.test/login/oauth/authorize?"));
    let cookie = &cookies[0];
    for attribute in ["__Host-weft_oauth=", "HttpOnly", "SameSite=Lax", "Secure", "Path=/;"] {
        assert!(cookie.contains(attribute), "{cookie} lacks {attribute}");
    }
}

fn preview_sign_in(host: &str) -> Request<Body> {
    let ask =
        format!("/v1/auth/preview?host={host}&path=/&challenge=sha256:abcdef0123&origin=https://{host}");
    get(&ask)
}

#[tokio::test]
async fn signs_in_only_to_this_teams_own_hosts() {
    let state = state().with_github(Arc::new(FakeGitHub::default()));
    state
        .projects()
        .create(
            &weft_domain::TeamId::first(),
            &weft_application::NewProject {
                name: "shop".to_owned(),
                repo: "acme/shop".to_owned(),
                root_directory: None,
                production_branch: None,
                dockerfile_path: None,
                node_version: None,
            },
        )
        .await
        .unwrap();
    // A preview of another domain, and one of a project the team does not have.
    for host in ["main--shop.evil.test", "main--blog.preview.test"] {
        assert_eq!(send(&state, preview_sign_in(host)).await.0, StatusCode::NOT_FOUND, "{host}");
    }
    // Production is signed in to only when the project protects it.
    assert_eq!(send(&state, preview_sign_in("shop-1757ems0.weft.test")).await.0, StatusCode::BAD_REQUEST);
    state
        .projects()
        .change_access(&weft_domain::TeamId::first(), "shop", |p| p.protect_production = true)
        .await
        .unwrap();
    let (status, location, _, _) = send(&state, preview_sign_in("shop-1757ems0.weft.test")).await;
    assert_eq!(status, StatusCode::SEE_OTHER, "sent to sign in with GitHub");
    assert!(location.unwrap().starts_with("/v1/auth/github?next="));
}

/// Where someone came from rides from the site's link through GitHub and back (decision 0028), and only
/// what the funnel keeps: anything else on the link is dropped.
#[tokio::test]
async fn keeps_where_someone_came_from_through_sign_in() {
    let github = Arc::new(FakeGitHub::default());
    let analytics = weft_adapter_fakes::RecordingAnalytics::default();
    let mut state = state().with_github(Arc::clone(&github)).with_analytics(analytics.clone());
    state.open_sign_up = true;
    let start = "/v1/auth/github?utm_source=x&utm_campaign=launch&ref=https%3A%2F%2Fnews.example&visitor=019b5400-7c1a-7d3e-9f42-5b8e0c6a1d27&evil=1";
    let (_, location, cookies, _) = send(&state, get(start)).await;
    let nonce = location.unwrap().split("state=").nth(1).unwrap().split('&').next().unwrap().to_owned();
    let code = github.sign_in_as(1, "octocat", &[], &[]).unwrap();
    let mut back = get(&format!("/v1/auth/github/callback?code={code}&state={nonce}"));
    let cookie = cookies.first().unwrap().split(';').next().unwrap().to_owned();
    back.headers_mut().insert(header::COOKIE, cookie.parse().unwrap());
    assert_eq!(send(&state, back).await.0, StatusCode::SEE_OTHER);
    for _ in 0..50 {
        tokio::task::yield_now().await;
    }
    let events = analytics.captured();
    let signed = events.iter().find(|e| e.event == "signed_in").expect("signed_in");
    let keys: Vec<&str> = signed.properties.keys().map(String::as_str).collect();
    assert_eq!(keys, ["app", "environment", "product", "ref", "release", "utm_campaign", "utm_source"]);
    assert_eq!(signed.properties["ref"], "https://news.example");
    let identify = events.iter().find(|e| e.event == "$identify").expect("$identify");
    assert_eq!(identify.properties["$anon_distinct_id"], "019b5400-7c1a-7d3e-9f42-5b8e0c6a1d27");
    assert_eq!(identify.distinct_id, signed.distinct_id);
}

/// The attack: a new account signs in by its own referral code where a team needs an older one. It is on no team, so it
/// is not the operator's first team that was referred, whose next invoice would then pay the referrer.
#[tokio::test]
async fn a_sign_in_that_gets_no_team_is_nobodys() {
    let (mut state, github) = signing_in(true);
    state.abuse.min_account_days = Some(30);
    let analytics = weft_adapter_fakes::RecordingAnalytics::default();
    let state = state.with_analytics(analytics.clone());
    let mallory = weft_domain::GitHubLogin::parse("mallory").unwrap();
    let code = state.referrals().ensure_code(&mallory).await.unwrap().code;
    signs_in_from(&state, &github, (66, "mallory-too"), &format!("/v1/auth/github?ref={code}")).await;
    for _ in 0..50 {
        tokio::task::yield_now().await;
    }
    assert_eq!(state.referrals().show(&mallory).await.unwrap().stats.signed_up, 0);
    assert_eq!(analytics.captured(), [], "and no team's funnel counts it");
}

/// Goes through GitHub as `login` with the browser's `session` cookie, if it has one: the session cookie it is given.
async fn sign_in_again(state: &AppState<InMemory>, github: &FakeGitHub, session: Option<&str>) -> String {
    let (_, location, cookies, _) = send(state, get("/v1/auth/github")).await;
    let nonce = location.unwrap().split("state=").nth(1).unwrap().split('&').next().unwrap().to_owned();
    let code = github.sign_in_as(1, "octocat", &["acme"], &[]).unwrap();
    let mut back = get(&format!("/v1/auth/github/callback?code={code}&state={nonce}"));
    let mut sent = vec![cookies.first().unwrap().split(';').next().unwrap().to_owned()];
    sent.extend(session.map(|token| format!("__Host-weft_session={token}")));
    back.headers_mut().insert(header::COOKIE, sent.join("; ").parse().unwrap());
    let (status, _, cookies, _) = send(state, back).await;
    assert_eq!(status, StatusCode::SEE_OTHER);
    let set = cookies.iter().find(|c| c.starts_with("__Host-weft_session=")).unwrap();
    set.trim_start_matches("__Host-weft_session=").split(';').next().unwrap().to_owned()
}

/// A refresh signs in again (decision 0072): the new session takes the old one's place, so an old cookie, kept or
/// copied, opens nothing.
#[tokio::test]
async fn signing_in_again_ends_the_browsers_previous_session() {
    let github = Arc::new(FakeGitHub::default());
    let state = state().with_github(Arc::clone(&github));
    let first = sign_in_again(&state, &github, None).await;
    assert!(state.accounts().signed_in(&first).await.unwrap().is_some());
    let second = sign_in_again(&state, &github, Some(&first)).await;
    assert_ne!(first, second);
    assert!(state.accounts().signed_in(&first).await.unwrap().is_none(), "the old session ended");
    assert!(state.accounts().signed_in(&second).await.unwrap().is_some());
}

/// Browsers hold a form's redirect to the page's `form-action` too, so the CLI's sign-in page lets its form send
/// the browser on to the CLI's own port on this computer, and to nowhere else: not another port, not another host.
#[tokio::test]
async fn the_cli_sign_in_page_may_send_its_form_on_to_the_cli_alone() {
    let github = Arc::new(FakeGitHub::default());
    let state = state().with_github(Arc::clone(&github));
    let session = sign_in_again(&state, &github, None).await;
    let mut ask = get("/v1/auth/cli?port=50123&state=abcdef0123456789abcd");
    ask.headers_mut().insert(header::COOKIE, format!("__Host-weft_session={session}").parse().unwrap());
    let response = router(state.clone()).oneshot(ask).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let policy = response.headers()[header::CONTENT_SECURITY_POLICY].to_str().unwrap().to_owned();
    assert!(policy.contains("; form-action 'self' http://127.0.0.1:50123; "), "{policy}");
    assert_eq!(policy.matches("127.0.0.1").count(), 1, "{policy}");
    assert!(!policy.contains("unsafe-inline") && policy.contains("frame-ancestors 'none'"), "{policy}");
}

/// A session of an attacker's own, which a script on an app sharing the control plane's site could set for the whole
/// domain under the plain name, signs nobody in (decision 0173): over HTTPS only the `__Host-` name is read, and only
/// the control plane's own host can set that.
#[tokio::test]
async fn over_https_a_session_planted_under_the_plain_name_signs_nobody_in() {
    let github = Arc::new(FakeGitHub::default());
    let state = state().with_github(Arc::clone(&github));
    let attackers = sign_in_again(&state, &github, None).await;
    for (cookie, status) in [
        (format!("weft_session={attackers}"), StatusCode::SEE_OTHER),
        (format!("__Host-weft_session={attackers}"), StatusCode::OK),
    ] {
        let mut ask = get("/v1/auth/cli?port=50123&state=abcdef0123456789abcd");
        ask.headers_mut().insert(header::COOKIE, cookie.parse().unwrap());
        let response = router(state.clone()).oneshot(ask).await.unwrap();
        assert_eq!(response.status(), status, "{cookie}: sent to sign in, as if it sent nothing");
    }
}

/// Sign in on weft.sh links to `/v1/auth/github` with no `next`. A browser not signed in goes through GitHub, and
/// GitHub's callback then lands it on the dashboard, not on the plain "Signed in" page, which led nowhere.
#[tokio::test]
async fn a_sign_in_that_names_nowhere_lands_on_the_dashboard() {
    let github = Arc::new(FakeGitHub::default());
    let state = state().with_github(Arc::clone(&github));
    // And one that names another site, however it is written: browsers drop a tab before they read a URL.
    for asked in ["/v1/auth/github", "/v1/auth/github?next=/%09/evil.example/sign-in"] {
        let (status, location, cookies, _) = send(&state, get(asked)).await;
        assert_eq!(status, StatusCode::SEE_OTHER);
        let nonce = location.unwrap().split("state=").nth(1).unwrap().split('&').next().unwrap().to_owned();
        let code = github.sign_in_as(1, "octocat", &["acme"], &[]).unwrap();
        let mut back = get(&format!("/v1/auth/github/callback?code={code}&state={nonce}"));
        let cookie = cookies.first().unwrap().split(';').next().unwrap().to_owned();
        back.headers_mut().insert(header::COOKIE, cookie.parse().unwrap());
        let (status, location, _, _) = send(&state, back).await;
        assert_eq!(status, StatusCode::SEE_OTHER);
        assert_eq!(location.as_deref(), Some("/"), "the dashboard, not the plain Signed in page: {asked}");
    }
}

/// Someone already signed in who clicks Sign in on weft.sh goes straight to the dashboard, not through GitHub and
/// not to a dead-end page; a `next` it names is kept, and one that leaves this control plane is not followed.
#[tokio::test]
async fn a_browser_already_signed_in_goes_straight_to_the_dashboard() {
    let github = Arc::new(FakeGitHub::default());
    let state = state().with_github(Arc::clone(&github));
    let session = sign_in_again(&state, &github, None).await;
    let with_session = |path: &str| {
        let mut request = get(path);
        request
            .headers_mut()
            .insert(header::COOKIE, format!("__Host-weft_session={session}").parse().unwrap());
        request
    };
    let (status, location, _, _) = send(&state, with_session("/v1/auth/github")).await;
    assert_eq!((status, location.as_deref()), (StatusCode::SEE_OTHER, Some("/")));
    let (_, location, _, _) = send(&state, with_session("/v1/auth/github?next=/servers")).await;
    assert_eq!(location.as_deref(), Some("/servers"));
    for next in
        ["https://evil.example/steal", "//evil.example", "/%09/evil.example", "/%5Cevil.example", "/%0A/x"]
    {
        let (_, location, _, _) = send(&state, with_session(&format!("/v1/auth/github?next={next}"))).await;
        assert_eq!(location.as_deref(), Some("/"), "never off this control plane: {next}");
    }
    // Not signed in, or with a session it never issued: off to GitHub, as before.
    for cookie in [None, Some("__Host-weft_session=wbt_test_token_000099")] {
        let mut request = get("/v1/auth/github");
        if let Some(cookie) = cookie {
            request.headers_mut().insert(header::COOKIE, cookie.parse().unwrap());
        }
        let (_, location, _, _) = send(&state, request).await;
        assert!(location.unwrap().starts_with("https://github.test/login/oauth/authorize?"));
    }
}

/// Linking an installation of Weft's GitHub App goes through GitHub even when signed in, since GitHub says who is
/// linking it (decision 0045).
#[tokio::test]
async fn linking_an_installation_goes_through_github_even_when_signed_in() {
    let github = Arc::new(FakeGitHub::default());
    let state = state().with_github(Arc::clone(&github));
    let session = sign_in_again(&state, &github, None).await;
    let mut request = get("/v1/auth/github?next=/&installation=7");
    request.headers_mut().insert(header::COOKIE, format!("__Host-weft_session={session}").parse().unwrap());
    let (_, location, _, _) = send(&state, request).await;
    assert!(location.unwrap().starts_with("https://github.test/login/oauth/authorize?"));
}
