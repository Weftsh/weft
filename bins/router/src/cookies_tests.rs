//! Weft's own cookies over HTTPS (decision 0173), tried the way a script on a sibling host would: a cookie under the
//! plain name, set for the whole domain and carrying a real session, verifier, share link or bypass token, opens
//! nothing; only the `__Host-` name this router set is read.

use std::sync::Arc;

use axum::extract::Request;
use axum::http::{HeaderMap, HeaderValue, StatusCode};
use http_body_util::BodyExt;
use serde_json::json;
use tower::ServiceExt;
use weft_adapter_crypto::{Ed25519Signer, RandomTokens};
use weft_adapter_fakes::ManualClock;
use weft_contracts::{NamedGroups, PreviewGrant, ShareLink};
use weft_ports::{Signer, Tokens};
use weft_testkit::TempDir;

use crate::{RouterState, router};

const HOST: &str = "x--shop.preview.test";
const NOW: u64 = 1_000_000;
const PREVIEW: &str = "<h1>Preview</h1>";

/// A preview of `prj_shop` behind sign-in for octocat, that share links signed by `signer` and `token` open.
fn data(signer: &Ed25519Signer, token: &str) -> TempDir {
    let dir = TempDir::new("router-cookies");
    let routes = json!({
        "routes": [{"host": HOST, "project": "prj_shop", "revision": "rev_1", "environment": "preview"}],
        "sign_in": {"url": "http://cp.test", "key": signer.public_key(), "members": ["octocat"]},
        "access": [{"project": "prj_shop", "allowed": ["team-members", "share-links"], "protect_production": false}],
        "key": signer.public_key(),
        "bypass": [{"project": "prj_shop", "digest": RandomTokens.digest(token), "scope": "previews"}]
    });
    std::fs::write(dir.path().join("routes.json"), routes.to_string()).unwrap();
    std::fs::create_dir_all(dir.path().join("builds/prj_shop/rev_1")).unwrap();
    std::fs::write(dir.path().join("builds/prj_shop/rev_1/index.html"), PREVIEW).unwrap();
    let spec = json!({
        "source": "Detected", "build": {"output_directory": null, "env": {}}, "services": [],
        "redirects": [], "rewrites": [], "headers": [],
        "url_style": {"clean_urls": false, "trailing_slash": null},
        "crons": [], "functions": [], "images": null,
        "branches": {"ignore_command": null, "deployments_enabled": true, "per_branch": {}},
        "warnings": []
    });
    std::fs::write(dir.path().join("builds/prj_shop/rev_1.deploy.json"), spec.to_string()).unwrap();
    dir
}

/// The grant the control plane signs for octocat on HOST, its challenge made from `verifier`.
fn grant(signer: &impl Signer, verifier: &str) -> String {
    let grant = PreviewGrant {
        host: HOST.to_owned(),
        project: "prj_shop".to_owned(),
        login: "octocat".to_owned(),
        github_id: None,
        groups: NamedGroups::default(),
        issued_at: NOW,
        expires_at: NOW + 60_000,
        challenge: RandomTokens.digest(verifier),
    };
    grant.encode(|json| signer.sign(json))
}

/// A browser's request for `path` to a router its visitors reach over `scheme`, with `headers`.
async fn open(
    dir: &TempDir,
    scheme: &str,
    path: &str,
    headers: &[(&str, &str)],
) -> (StatusCode, HeaderMap, String) {
    let mut request = Request::builder().uri(path).header("host", HOST).header("accept", "text/html");
    for (name, value) in headers {
        request = request.header(*name, value.as_bytes());
    }
    let state = RouterState::new(dir.path()).with_scheme(scheme).with_clock(ManualClock::at(NOW + 1));
    let response =
        router(Arc::new(state)).oneshot(request.body(axum::body::Body::empty()).unwrap()).await.unwrap();
    let (status, headers) = (response.status(), response.headers().clone());
    let body = response.into_body().collect().await.unwrap().to_bytes();
    (status, headers, String::from_utf8_lossy(&body).into_owned())
}

fn set_cookies(headers: &HeaderMap) -> Vec<String> {
    headers.get_all("set-cookie").iter().map(|value| value.to_str().unwrap().to_owned()).collect()
}

/// Whether `cookie` is one a browser keeps for this host alone: a `__Host-` name, `Secure`, `Path=/`, no `Domain`.
fn host_only(cookie: &str) -> bool {
    cookie.starts_with("__Host-")
        && cookie.contains("; Secure")
        && cookie.contains("; Path=/;")
        && !cookie.to_ascii_lowercase().contains("domain=")
}

#[tokio::test]
async fn over_https_a_session_is_read_only_by_the_name_no_other_host_can_set() {
    let signer = Ed25519Signer::ephemeral();
    let dir = data(&signer, "wbt_token");
    let session = format!("{}~wbt_v", grant(&signer, "wbt_v"));
    let ours = format!("__Host-weft_preview={session}");
    let (status, _, body) = open(&dir, "https", "/", &[("cookie", &ours)]).await;
    assert_eq!((status, body.as_str()), (StatusCode::OK, PREVIEW));
    // The attacker's own session, which a script on any app under the domain could set for all of it: the visitor
    // would browse the preview as the attacker.
    let planted = format!("weft_preview={session}");
    let (status, _, body) = open(&dir, "https", "/", &[("cookie", &planted)]).await;
    assert_eq!(status, StatusCode::SEE_OTHER, "sent to sign in, as if it sent nothing: {body}");
    // Over plain HTTP a browser refuses the prefix, so the plain name is the only one there.
    let (status, _, _) = open(&dir, "http", "/", &[("cookie", &planted)]).await;
    assert_eq!(status, StatusCode::OK);
    let (status, _, _) = open(&dir, "http", "/", &[("cookie", &ours)]).await;
    assert_eq!(status, StatusCode::SEE_OTHER);
}

#[tokio::test]
async fn over_https_sign_in_keeps_its_verifier_and_its_session_for_this_host_alone() {
    let signer = Ed25519Signer::ephemeral();
    let dir = data(&signer, "wbt_token");
    let (status, headers, _) = open(&dir, "https", "/docs", &[]).await;
    assert_eq!(status, StatusCode::SEE_OTHER);
    let pending = set_cookies(&headers);
    assert!(pending.len() == 1 && pending[0].starts_with("__Host-weft_pending=wbt_"), "{pending:?}");
    assert!(host_only(&pending[0]), "{pending:?}");
    let link = format!("/.weft/auth?grant={}&path=%2Fdocs", grant(&signer, "wbt_mine"));
    // A verifier planted under the plain name, to sign the visitor in as whoever made the grant, is not read.
    let (status, _, body) = open(&dir, "https", &link, &[("cookie", "weft_pending=wbt_mine")]).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED, "{body}");
    let (status, headers, _) =
        open(&dir, "https", &link, &[("cookie", "__Host-weft_pending=wbt_mine")]).await;
    assert_eq!((status, headers["location"].to_str().unwrap()), (StatusCode::SEE_OTHER, "/docs"));
    let set = set_cookies(&headers);
    assert!(set.iter().all(|cookie| host_only(cookie)), "{set:?}");
    assert!(set.iter().any(|cookie| cookie.starts_with("__Host-weft_preview=")), "{set:?}");
    assert!(
        set.iter().any(|cookie| cookie.starts_with("__Host-weft_pending=; Path=/; Max-Age=0")),
        "{set:?}"
    );
}

#[tokio::test]
async fn over_https_share_links_and_bypass_tokens_are_kept_for_this_host_alone() {
    let signer = Ed25519Signer::ephemeral();
    let dir = data(&signer, "wbt_token");
    let link = ShareLink {
        kind: ShareLink::KIND.to_owned(),
        project: "prj_shop".to_owned(),
        issued_at: 0,
        expires_at: NOW + 60_000,
        id: None,
    }
    .encode(|json| signer.sign(json));
    let (status, headers, _) = open(&dir, "https", &format!("/.weft/share?link={link}"), &[]).await;
    let set = set_cookies(&headers);
    assert_eq!(status, StatusCode::SEE_OTHER);
    assert!(set.len() == 1 && set[0].starts_with("__Host-weft_share=") && host_only(&set[0]), "{set:?}");
    let asked = [("x-weft-protection-bypass", "wbt_token"), ("x-weft-set-bypass-cookie", "true")];
    let (status, headers, _) = open(&dir, "https", "/", &asked).await;
    let set = set_cookies(&headers);
    assert_eq!(status, StatusCode::OK);
    assert!(
        set.len() == 1 && set[0].starts_with("__Host-weft_bypass=wbt_token") && host_only(&set[0]),
        "{set:?}"
    );
    for (name, value) in [("weft_share", link.as_str()), ("weft_bypass", "wbt_token")] {
        let (status, _, body) = open(&dir, "https", "/", &[("cookie", &format!("{name}={value}"))]).await;
        assert!(status != StatusCode::OK && body != PREVIEW, "{name} under its plain name: {status}");
        let (status, _, body) =
            open(&dir, "https", "/", &[("cookie", &format!("__Host-{name}={value}"))]).await;
        assert_eq!((status, body.as_str()), (StatusCode::OK, PREVIEW), "{name} under its own name");
    }
}

#[test]
fn an_app_is_sent_weft_cookies_by_neither_name() {
    let mut headers = HeaderMap::new();
    let sent = "theme=dark; __Host-weft_preview=g~v; weft_preview=x; __Host-weft_pending=v; __Host-weft_share=s; \
                __Host-weft_bypass=t; weft_bypass=t; __Host-weft_service=p; weft_service=p; \
                __Host-weft_previewer=kept; __Host-id=1";
    headers.insert("cookie", sent.parse().unwrap());
    crate::admitted::strip_credentials(&mut headers);
    assert_eq!(headers["cookie"], "theme=dark; __Host-weft_previewer=kept; __Host-id=1");
}

/// A cookie a page sets with a name or a city in it is sent as it was set, in bytes no header's text may hold. Read as
/// text, the whole `Cookie` header was dropped: the visitor's session with it, and every cookie of the app's.
#[tokio::test]
async fn a_cookie_that_is_not_ascii_takes_no_other_with_it() {
    let signer = Ed25519Signer::ephemeral();
    let dir = data(&signer, "wbt_token");
    let cookies =
        format!("name=J\u{f6}rg; __Host-weft_preview={}~wbt_v; theme=dark", grant(&signer, "wbt_v"));
    let (status, _, body) = open(&dir, "https", "/", &[("cookie", &cookies)]).await;
    assert_eq!((status, body.as_str()), (StatusCode::OK, PREVIEW), "still signed in");

    let sent = b"name=J\xf6rg; __Host-weft_bypass=t; theme=dark; weft_smoke=g";
    let mut headers = HeaderMap::new();
    headers.insert("cookie", HeaderValue::from_bytes(sent).unwrap());
    crate::admitted::strip_credentials(&mut headers);
    assert_eq!(headers["cookie"].as_bytes(), b"name=J\xf6rg; theme=dark", "the app's own, byte for byte");
    let pair = |name: &str, value: &str| (name.to_owned(), value.to_owned());
    let read = crate::cookies::readable(&headers);
    assert_eq!(read, [pair("name", "J\u{fffd}rg"), pair("theme", "dark")], "what the build's routes read");
}
