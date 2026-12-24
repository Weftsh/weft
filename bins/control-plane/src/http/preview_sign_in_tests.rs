//! Signing in to a preview: where a grant is sent, and what it says of whoever it is for (decision 0014).

use http_body_util::BodyExt;
use tower::ServiceExt;
use weft_adapter_fakes::AccountRead;
use weft_application::NewProject;
use weft_domain::{GitHubLogin, Invitation, TeamId};
use weft_ports::InvitationStore;

use super::*;
use crate::errors::Said;
use crate::http::reused_login_tests::{signing_in, signs_in, signs_in_with, with_cookie};
use crate::http::sign_in_tests::{get, send};
use crate::state::InMemory;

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

/// Octocat's browser, signed in and on no team, and a project of the first team's whose previews are for its members.
struct Asking {
    state: AppState<InMemory>,
    project: Project,
    cookie: String,
}

/// What it is answered: the status, where it is sent, the page, and why, for the control plane's log.
struct Answered {
    status: StatusCode,
    to: String,
    page: String,
    why: String,
}

impl Asking {
    async fn new() -> Self {
        let (state, github) = signing_in(false);
        let shop = NewProject {
            name: "shop".to_owned(),
            repo: "acme/shop".to_owned(),
            root_directory: None,
            production_branch: None,
            dockerfile_path: None,
            node_version: None,
        };
        let project = state.projects().create(&TeamId::first(), &shop).await.unwrap();
        let (cookie, _) = signs_in(&state, &github, (7, "octocat")).await;
        Self { state, project, cookie }
    }

    fn preview(&self) -> String {
        format!("main--shop-{}.preview.test", project_scope(&self.project.id))
    }

    async fn asks(&self, host: &str) -> Answered {
        let at = address(host, "/", "sha256:abcdef0123", &format!("https://{host}"));
        let request = with_cookie(get(&at), &self.cookie);
        let answer = crate::http::router(self.state.clone()).oneshot(request).await.unwrap();
        let (status, to) = (answer.status(), answer.headers().get(header::LOCATION));
        let to = to.map(|to| to.to_str().unwrap().to_owned()).unwrap_or_default();
        let why = answer.extensions().get::<Said>().map(|Said(why)| why.clone()).unwrap_or_default();
        let page = answer.into_body().collect().await.unwrap().to_bytes();
        Answered { status, to, page: String::from_utf8(page.to_vec()).unwrap(), why }
    }

    /// Asked for `host` while a read fails: no yes and no no, and `why` is for the log alone.
    async fn is_told_to_try_again(&self, host: &str, why: &str) {
        let answer = self.asks(host).await;
        assert_eq!(answer.status, StatusCode::SERVICE_UNAVAILABLE, "{host}: {}", answer.page);
        assert_eq!(answer.to, "", "no grant is made, and nobody is sent on");
        assert!(answer.page.contains("Try again"), "{}", answer.page);
        assert!(answer.why.contains(why), "{:?}", answer.why);
        assert!(!answer.page.contains(why), "{}", answer.page);
        assert_eq!(self.refusals().await, 0, "the policy kept nobody out");
    }

    /// How many refusals the project's logs hold.
    async fn refusals(&self) -> usize {
        let lines = self.state.logs().read(&self.project.id, None, 100).await.unwrap();
        lines.iter().filter(|line| line.text.contains("the project's policy keeps them out")).count()
    }
}

#[tokio::test]
async fn a_project_that_cannot_be_read_is_not_said_to_be_none() {
    let asking = Asking::new().await;
    let production = format!("shop-{}.weft.test", project_scope(&asking.project.id));
    let own = CustomDomain::parse("www.shop.example", &[]).unwrap();
    asking.state.custom_domains.add(&asking.project.id, &own).await.unwrap();
    asking.state.projects.fail(true);
    for host in [&asking.preview(), &production, own.as_str()] {
        asking.is_told_to_try_again(host, "the fake projects were told to fail").await;
    }
    asking.state.projects.fail(false);
    asking.state.custom_domains.fail(true);
    asking.is_told_to_try_again(own.as_str(), "the fake domains were told to fail").await;
    asking.state.custom_domains.fail(false);
    for nobodys in ["main--blog-1757ems0.preview.test", "www.other.example"] {
        let answer = asking.asks(nobodys).await;
        assert_eq!(answer.status, StatusCode::NOT_FOUND, "{nobodys}: {}", answer.page);
    }
}

#[tokio::test]
async fn a_member_is_not_refused_while_the_members_cannot_be_read() {
    let asking = Asking::new().await;
    asking.state.accounts().add_member(&TeamId::first(), "octocat").await.unwrap();
    asking.state.accounts.fail_read(AccountRead::Members);
    asking.is_told_to_try_again(&asking.preview(), "told to fail Members").await;
    asking.state.accounts.fail_read(None);
    let answer = asking.asks(&asking.preview()).await;
    assert!(answer.to.contains("grant="), "{} {}", answer.to, answer.page);
}

#[tokio::test]
async fn somebody_the_policy_names_is_not_refused_while_it_cannot_be_read_whom_it_means() {
    let asking = Asking::new().await;
    let named = |policy: &mut AccessPolicy| {
        policy.github_users.insert("octocat".to_owned());
    };
    asking.state.projects().change_access(&TeamId::first(), "shop", named).await.unwrap();
    asking.state.accounts.fail_read(AccountRead::Named);
    asking.is_told_to_try_again(&asking.preview(), "told to fail Named").await;
    asking.state.accounts.fail_read(None);
    let answer = asking.asks(&asking.preview()).await;
    assert!(answer.to.contains("grant="), "{} {}", answer.to, answer.page);
}

#[tokio::test]
async fn somebody_asked_onto_the_team_is_not_refused_while_that_cannot_be_read() {
    let asking = Asking::new().await;
    asking.state.accounts.fail_read(AccountRead::Invited);
    asking.is_told_to_try_again(&asking.preview(), "told to fail Invited").await;
    asking.state.accounts.fail_read(None);
    // Nobody asked them: refused, and the project's logs say so.
    let answer = asking.asks(&asking.preview()).await;
    assert_eq!((answer.status, asking.refusals().await), (StatusCode::FORBIDDEN, 1), "{}", answer.page);
    let login = GitHubLogin::parse("octocat").unwrap();
    let (team, by, at) = (TeamId::first(), "alice".to_owned(), asking.state.clock.now());
    asking.state.accounts.invite(Invitation { team, login, github_id: None, by, at }).await.unwrap();
    let answer = asking.asks(&asking.preview()).await;
    assert!(answer.to.starts_with("/v1/auth/join?next="), "{} {}", answer.to, answer.page);
}
