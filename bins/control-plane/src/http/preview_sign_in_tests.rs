//! Signing in to a preview: where a grant is sent, and what it says of whoever it is for (decision 0014).

use weft_application::NewProject;
use weft_domain::TeamId;

use super::*;
use crate::http::reused_login_tests::{signing_in, signs_in_with, with_cookie};
use crate::http::sign_in_tests::{get, send};

const HTTPS: &str = "https://cp.weft.test";
/// A control plane someone runs on their own network, with nothing in front of it.
const HTTP: &str = "http://10.0.0.5:4700";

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
    let fine = ask("main--shop-1757ems0.preview.test", "https://main--shop-1757ems0.preview.test", "/docs");
    assert!(checked(&fine, HTTPS).is_ok());
    let other_origin = ask("main--shop-1757ems0.preview.test", "https://evil.test", "/");
    assert!(checked(&other_origin, HTTPS).is_err(), "the grant would go to another host");
    for off_site in ["//evil.test/x", "/\\evil.test/x", "/\t/evil.test/x"] {
        let host = "main--shop-1757ems0.preview.test";
        let asked = ask(host, &format!("https://{host}"), off_site);
        assert_eq!(checked(&asked, HTTPS).map(|c| c.1), Ok(LocalPath::root()), "{off_site:?}");
    }
}

#[test]
fn sends_a_grant_back_to_the_port_the_router_answered_on_but_no_other_host() {
    let host = "main--shop-1757ems0.preview.test";
    assert!(checked(&ask(host, "http://main--shop-1757ems0.preview.test:8081", "/"), HTTP).is_ok());
    assert!(checked(&ask(host, "https://main--shop-1757ems0.preview.test:8443", "/"), HTTPS).is_ok());
    for bad in [
        "http://evil.test:8081",
        "http://main--shop-1757ems0.preview.test:80x",
        "http://main--shop-1757ems0.preview.test:+80",
        "http://main--shop-1757ems0.preview.test:",
        "http://main--shop-1757ems0.preview.test:99999",
        "http://main--shop-1757ems0.preview.test:8081@evil.test",
        "http://main--shop-1757ems0.preview.test:8081/x",
    ] {
        assert_eq!(checked(&ask(host, bad, "/"), HTTP).map(|c| c.0), Err(NotSent::NotTheHosts), "{bad}");
    }
}

#[test]
fn a_control_plane_on_https_sends_no_grant_in_the_clear_but_to_this_machine() {
    let origin =
        |origin, host, public_url| HostOrigin::parse(origin, host, public_url).map(|origin| origin.0);
    let sent = |to: &str| Ok(to.to_owned());
    let host = "shop.weft.test";
    assert_eq!(origin("http://shop.weft.test", host, HTTPS), Err(NotSent::PlainHttp));
    assert_eq!(origin("http://shop.weft.test:8081", host, HTTPS), Err(NotSent::PlainHttp));
    assert_eq!(origin("https://shop.weft.test", host, HTTPS), sent("https://shop.weft.test"));
    // Everything there is on plain HTTP, as its operator set it up.
    assert_eq!(origin("http://shop.weft.test", host, HTTP), sent("http://shop.weft.test"));
    let local = "http://shop.preview.weft.localhost:8080";
    assert_eq!(origin(local, "shop.preview.weft.localhost", HTTPS), sent(local));
    assert_eq!(origin("http://notlocalhost", "notlocalhost", HTTPS), Err(NotSent::PlainHttp));
}

/// Someone signed in who may open a preview, asked for a grant to it over each scheme, and what the one they get says.
#[tokio::test]
async fn a_grant_goes_over_https_and_says_only_the_organisations_the_policy_names() {
    let (state, github) = signing_in(false);
    let shop = NewProject {
        name: "shop".to_owned(),
        repo: "acme/shop".to_owned(),
        root_directory: None,
        production_branch: None,
        dockerfile_path: None,
        node_version: None,
    };
    let shop = state.projects().create(&TeamId::first(), &shop).await.unwrap();
    state
        .projects()
        .change_access(&TeamId::first(), "shop", |policy| {
            policy.github_orgs.insert("acme".to_owned());
        })
        .await
        .unwrap();
    let code = github.sign_in_as(7, "octocat", &["acme", "secret-co"], &["acme/layoffs"]).unwrap();
    let cookie = signs_in_with(&state, &code, "/v1/auth/github").await.0;
    let host = format!("main--shop-{}.preview.test", project_scope(&shop.id));
    let asked = async |at: &str| {
        let (status, location, _, page) = send(&state, with_cookie(get(at), &cookie)).await;
        (status, location.unwrap_or_default(), page)
    };
    let plain = address(&host, "/docs", "sha256:abcdef0123", &format!("http://{host}"));
    let (status, sent, page) = asked(&plain).await;
    assert_eq!((status, sent.as_str()), (StatusCode::BAD_REQUEST, ""), "whoever is on the way could read it");
    // Behind something that does TLS for a router not told of it, the page leads on over HTTPS.
    let there = page.split("href=\"").nth(1).and_then(|rest| rest.split('"').next()).unwrap_or_default();
    let (_, sent, page) = asked(&there.replace("&amp;", "&")).await;
    assert!(
        sent.starts_with(&format!("https://{host}/")) && sent.ends_with("&path=%2Fdocs"),
        "{sent} {page}"
    );
    let grant = sent.split("grant=").nth(1).unwrap_or_else(|| panic!("no grant: {sent} {page}"));
    let grant = PreviewGrant::decode(grant.split('&').next().unwrap(), |_, _| true).unwrap();
    assert_eq!(grant.groups.orgs().into_iter().collect::<Vec<_>>(), ["acme"]);
    assert!(grant.groups.teams().is_empty(), "{grant:?}");
}
