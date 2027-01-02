//! Each page's policy names exactly its own inline scripts and styles: these try a script slipped into a comment, an
//! attribute that only looks like `src`, a page served compressed, and pages with no policy of their own.

use axum::extract::State;
use axum::http::{Method, StatusCode, header};
use axum::response::{Html, IntoResponse};

use super::{Inline, NOT_A_PAGE, OnDisk, TRANSPORT_SECURITY, guard};
use crate::http::pages::{Page, page};
use crate::http::router;
use crate::http::session_tests::send;
use crate::http::tests::{TOKEN, state};

const ALERT: &str = "'sha256-bhHHL3z2vDgxUt0W3dWQOrprscmda2Y5pLsLg4GF+pI='";
const NEXT: &str = "'sha256-MtNathcL7FFo76nJ83KzxKslrQM9BY73dB09RyHWaLo='";
const RED: &str = "'sha256-FcQqt3aNlV7AZnGV4zkQRVeCeJOxbMPnQSx258L803E='";
const SEGOE: &str = "'sha256-1K6ehTZJOz8LJC5stLUXYxhQZSGcP1+qeB0OLv22rDk='";

fn policy(html: &str) -> String {
    policy_with(html, None)
}

fn policy_with(html: &str, analytics: Option<&str>) -> String {
    let domains =
        weft_contracts::Domains { platform: "weft.test".into(), previews: "preview.weft.test".into() };
    OnDisk(html.into()).policy(&domains, analytics).to_str().unwrap().to_owned()
}

fn set(texts: &[&str]) -> std::collections::BTreeSet<String> {
    texts.iter().map(|text| (*text).to_owned()).collect()
}

#[test]
fn names_each_inline_script_and_style_by_its_hash_and_nothing_inline_else() {
    let html = "<!doctype html><html><head><script src=\"/_next/static/chunks/a.js\" async></script>\
                <script>self.__next_f=[]</script><style>body{color:red}</style></head>\
                <body><div style=\"font-family:&quot;Segoe UI&quot;;height:1px\">404</div>\
                <SCRIPT type=\"text/javascript\">alert(1)</SCRIPT ></body></html>";
    assert_eq!(
        policy(html),
        format!(
            "default-src 'self'; script-src 'self' {ALERT} {NEXT}; style-src 'self' 'unsafe-hashes' {RED} {SEGOE}; \
             connect-src 'self' https://*.weft.test https://*.preview.weft.test; object-src 'none'; base-uri 'none'; \
             form-action 'self'; frame-ancestors 'none'"
        )
    );
}

#[test]
fn names_the_analytics_origin_for_connecting_where_the_control_plane_sends_its_own() {
    let html = "<html><head></head><body>Projects</body></html>";
    assert!(
        policy_with(html, Some("https://us.i.posthog.com")).contains(
            "connect-src 'self' https://*.weft.test https://*.preview.weft.test https://us.i.posthog.com;"
        ),
        "the dashboard may send its pageviews where the control plane sends its events"
    );
    assert!(
        !policy(html).contains("posthog"),
        "with no analytics set, no origin outside the platform's own is named"
    );
}

/// A page somebody forgot to escape a value in: a policy read from the page as it is answered would name that script's
/// hash, and the browser would run it.
#[tokio::test]
async fn runs_no_script_slipped_into_a_page_the_control_plane_writes() {
    let slipped = "<p>Signed in as <script>alert(1)</script></p>";
    let written = guard(State(state()), page("Signed in", slipped).into_response()).await;
    let policy = written.headers()[header::CONTENT_SECURITY_POLICY].to_str().unwrap();
    assert!(policy.starts_with("default-src 'none'; style-src 'sha256-"), "{policy}");
    assert!(
        !policy.contains(ALERT) && !policy.contains("script-src") && !policy.contains("unsafe"),
        "{policy}"
    );
    assert_eq!(policy, page_policy_of(page("Anything", "else")), "the same whatever the page says");
    let bare = guard(State(state()), Html(slipped).into_response()).await;
    assert_eq!(bare.headers()[header::CONTENT_SECURITY_POLICY], NOT_A_PAGE, "nor on a page with no policy");
}

fn page_policy_of(page: Page) -> String {
    page.into_response().headers()[header::CONTENT_SECURITY_POLICY].to_str().unwrap().to_owned()
}

#[test]
fn a_page_sending_its_form_to_a_program_here_may_send_it_there_and_nowhere_else() {
    let form = || page("Sign in the CLI", "<form method=post action=/v1/auth/cli></form>");
    let plain = page_policy_of(form());
    assert!(plain.contains("form-action 'self'; "), "{plain}");
    let sending = page_policy_of(form().sending_forms_to(vec!["http://127.0.0.1:50123".to_owned()]));
    assert_eq!(sending, plain.replace("form-action 'self';", "form-action 'self' http://127.0.0.1:50123;"));
}

/// An answer may hold a token, a team's variables or a server's install key: nothing keeps it unless it says it may be
/// kept, as the dashboard's files and the OpenAPI document do.
#[tokio::test]
async fn an_answer_that_does_not_say_it_may_be_kept_is_kept_nowhere() {
    let app = router(state());
    let operator = format!("Bearer {TOKEN}");
    for path in
        ["/v1/projects", "/v1/servers/srv_1/install-script", "/v1/projects/shop/env/values/preview", "/"]
    {
        let answer = send(&app, Method::GET, path, &[(header::AUTHORIZATION, &operator)], None).await;
        assert_eq!(answer.header(header::CACHE_CONTROL), "no-store", "{path}: {}", answer.status);
    }
    let document = send(&app, Method::GET, weft_contracts::openapi::OPENAPI_ROUTE, &[], None).await;
    assert_eq!(document.header(header::CACHE_CONTROL), "public, max-age=300");
}

#[test]
fn a_page_with_nothing_inline_runs_only_its_own_files() {
    let policy = policy("<h1>Projects</h1><script src=\"/a.js\"></script>");
    assert!(
        policy.starts_with("default-src 'self'; script-src 'self'; style-src 'self'; connect-src"),
        "{policy}"
    );
    assert!(!policy.contains("unsafe"), "{policy}");
}

#[test]
fn reads_what_a_browser_runs_not_what_only_looks_like_it() {
    // A script in a comment never runs; one whose attribute merely ends in `src` does; a `<` in a script is its text.
    let inline = Inline::read(
        "<!-- <script>alert(2)</script> --><script data-src=\"x\">alert(1)</script>\
         <script>if (a <b) {}</script><p title='a > b' style=color:red>x</p>",
    );
    assert_eq!(inline.scripts, set(&["alert(1)", "if (a <b) {}"]));
    assert_eq!(inline.style_attributes, set(&["color:red"]));
    assert!(inline.styles.is_empty());
}

#[test]
fn decodes_an_attribute_as_a_browser_does() {
    let inline = Inline::read("<p style=\"a:&quot;&#39;&#x27;&amp;&lt;&gt;&apos;&unknown;&\">");
    assert_eq!(inline.style_attributes, set(&["a:\"''&<>'&unknown;&"]));
}

#[test]
fn reads_a_page_cut_short_without_failing() {
    for cut in ["<script>alert(1)", "<p style=\"a", "<!-- open", "<", "<script", "<p a=b"] {
        let policy = policy(cut);
        assert!(policy.contains("frame-ancestors 'none'"), "{cut}: {policy}");
    }
}

/// A dashboard whose page runs an inline script, beside the Brotli copy its build writes, and an icon.
fn dashboard(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("weft-dashboard-policy-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("index.html"), "<h1>Projects</h1><script>self.__next_f=[]</script>").unwrap();
    std::fs::write(dir.join("index.html.br"), "brotli bytes").unwrap();
    std::fs::write(dir.join("404.html"), "<p>Not here</p><script>alert(1)</script>").unwrap();
    std::fs::write(dir.join("icon.svg"), "<svg><script>alert(1)</script></svg>").unwrap();
    dir
}

#[tokio::test]
async fn each_dashboard_page_runs_its_own_scripts_compressed_or_not() {
    let mut state = state();
    state.dashboard = Some(dashboard("pages"));
    let app = router(state);
    for accepts in ["br", ""] {
        let home = send(&app, Method::GET, "/", &[(header::ACCEPT_ENCODING, accepts)], None).await;
        let policy = home.header(header::CONTENT_SECURITY_POLICY);
        assert!(policy.contains(&format!("script-src 'self' {NEXT};")), "{accepts}: {policy}");
        assert!(!policy.contains(ALERT) && !policy.contains("unsafe-inline"), "{accepts}: {policy}");
        assert_eq!(home.header(header::X_CONTENT_TYPE_OPTIONS), "nosniff");
        // Asked again with what it has, it is told the same, so the policy it keeps is the page's.
        let tag = home.header(header::ETAG);
        let again = send(
            &app,
            Method::GET,
            "/",
            &[(header::ACCEPT_ENCODING, accepts), (header::IF_NONE_MATCH, &tag)],
            None,
        )
        .await;
        assert_eq!(again.status, StatusCode::NOT_MODIFIED);
        assert_eq!(again.header(header::CONTENT_SECURITY_POLICY), policy);
    }
    let missing = send(&app, Method::GET, "/nowhere", &[], None).await;
    assert_eq!(missing.status, StatusCode::NOT_FOUND);
    assert!(missing.header(header::CONTENT_SECURITY_POLICY).contains(&format!("script-src 'self' {ALERT};")));
    // An icon opened on its own runs nothing.
    let icon = send(&app, Method::GET, "/icon.svg", &[], None).await;
    assert_eq!(icon.header(header::CONTENT_SECURITY_POLICY), NOT_A_PAGE);
}

#[tokio::test]
async fn the_control_planes_own_pages_apply_only_their_own_style() {
    let app = router(state());
    let home = send(&app, Method::GET, "/", &[], None).await;
    assert_eq!(home.status, StatusCode::OK);
    let policy = home.header(header::CONTENT_SECURITY_POLICY);
    assert!(policy.starts_with("default-src 'none'; style-src 'sha256-"), "{policy}");
    assert!(!policy.contains("unsafe"), "{policy}");
    assert_eq!(home.header(header::X_CONTENT_TYPE_OPTIONS), "nosniff");
    let cli = send(&app, Method::GET, "/v1/auth/cli", &[], None).await;
    assert_eq!(cli.header(header::CONTENT_TYPE), "text/html; charset=utf-8");
    assert!(cli.header(header::CONTENT_SECURITY_POLICY).contains("form-action 'self'"));
    // An answer that is not a page is never sniffed as one.
    let document = send(&app, Method::GET, weft_contracts::openapi::OPENAPI_ROUTE, &[], None).await;
    assert_eq!(document.header(header::X_CONTENT_TYPE_OPTIONS), "nosniff");
    assert_eq!(document.header(header::CONTENT_SECURITY_POLICY), "");
}

/// A control plane that browsers reach over HTTPS tells them to come back over HTTPS alone, on every answer (pages,
/// the API, a refusal); one reached over plain HTTP says nothing of it, which a browser would ignore there anyway.
#[tokio::test]
async fn tells_browsers_to_use_https_alone_only_where_they_reach_it_over_https() {
    let mut reached = state();
    reached.public_url = "https://cp.weft.test".to_owned();
    let app = router(reached);
    for path in ["/", "/v1/auth/cli", weft_contracts::openapi::OPENAPI_ROUTE, "/v1/projects"] {
        let answer = send(&app, Method::GET, path, &[], None).await;
        assert_eq!(answer.header(header::STRICT_TRANSPORT_SECURITY), TRANSPORT_SECURITY, "{path}");
    }
    assert_eq!(TRANSPORT_SECURITY, "max-age=63072000", "two years, the names below it not named");
    let mut plain = state();
    plain.public_url = "http://cp.weft.test".to_owned();
    let answer = send(&router(plain), Method::GET, "/", &[], None).await;
    assert_eq!(answer.header(header::STRICT_TRANSPORT_SECURITY), "");
}
