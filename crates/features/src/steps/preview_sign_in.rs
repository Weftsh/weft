//! `preview-sign-in.feature`: a browser opening previews through the real router on its own port, signing in
//! at the real control plane, with a fake GitHub.

use cucumber::{given, then, when};

use super::builds::through_the_router;
use crate::browser::{AtGitHub, Browser, Page};
use crate::world::Weft;

const PREVIEW: &str = "The login preview";

fn github_id(login: &str) -> u64 {
    login.bytes().fold(11, |id, b| id * 31 + u64::from(b))
}

/// The scenario's browser, made the first time: previews and production resolve to the connected server's
/// router.
fn browser(world: &mut Weft) -> Browser {
    world.browser.take().unwrap_or_else(|| {
        let router = world.router.as_deref().expect("no server is connected");
        Browser::new().resolving(".preview.test", router).resolving(".weft.test", router)
    })
}

/// Opens `target` (`host/path`) in the scenario's browser, signing in at GitHub as `login` if asked to.
async fn open(world: &mut Weft, target: &str, login: Option<String>) -> Page {
    open_as(world, target, login, Vec::new()).await
}

/// The same, signing in as a member of the GitHub organisations `orgs`.
pub(crate) async fn open_as(
    world: &mut Weft,
    target: &str,
    login: Option<String>,
    orgs: Vec<String>,
) -> Page {
    if let Some(login) = &login {
        world.orgs.insert(login.clone(), orgs.clone());
    }
    let target = super::hosts::scoped_url(world, target).await;
    let mut browser = browser(world);
    let github = world.github.clone();
    let url = format!("http://{target}");
    let (browser, page) = tokio::task::spawn_blocking(move || {
        let orgs: Vec<&str> = orgs.iter().map(String::as_str).collect();
        let person = match (&login, &github) {
            (Some(login), Some(github)) => {
                Some(AtGitHub { github, id: github_id(login), login, orgs: &orgs })
            }
            _ => None,
        };
        let page = browser.visit(&url, person.as_ref());
        (browser, page)
    })
    .await
    .unwrap();
    world.browser = Some(browser);
    world.page = Some(page.clone());
    page
}

#[when(regex = r#"^(\S+) opens "([^"]+)" and signs in with GitHub$"#)]
async fn opens_and_signs_in(world: &mut Weft, login: String, target: String) {
    open(world, &target, Some(login)).await;
}

#[when(regex = r#"^(\S+) opens "([^"]+)" in another browser and signs in with GitHub$"#)]
async fn opens_in_another_browser(world: &mut Weft, login: String, target: String) {
    world.browser = None;
    open(world, &target, Some(login)).await;
}

#[given(regex = r#"^(\S+) opened "([^"]+)" and signed in with GitHub$"#)]
async fn opened_and_signed_in(world: &mut Weft, login: String, target: String) {
    let page = open(world, &target, Some(login)).await;
    assert!(page.status == 200 && page.body.contains(PREVIEW), "{page:?}");
}

#[when(regex = r#"^(\S+) opens "([^"]+)" again$"#)]
async fn opens_again(world: &mut Weft, _login: String, target: String) {
    open(world, &target, None).await;
}

#[then(expr = "the browser shows {string}")]
fn the_browser_shows(world: &mut Weft, text: String) {
    let page = world.page.as_ref().expect("no browser was used");
    assert!(page.status == 200 && page.body.contains(&text), "{page:?}");
}

#[then(expr = "the browser is still on {string}")]
async fn still_on(world: &mut Weft, target: String) {
    let target = super::hosts::scoped_url(world, &target).await;
    let page = world.page.as_ref().unwrap();
    assert_eq!(page.url, format!("http://{target}"));
}

#[then(expr = "the browser was never shown {string}")]
fn never_shown(world: &mut Weft, text: String) {
    let page = world.page.as_ref().unwrap();
    assert!(!page.body.contains(&text), "{page:?}");
}

#[then("that browser is not shown the preview")]
fn not_shown(world: &mut Weft) {
    never_shown(world, PREVIEW.to_owned());
}

#[given("the server refreshes its routes")]
#[when("the server refreshes its routes")]
pub(super) async fn refreshes(world: &mut Weft) {
    let agent = std::sync::Arc::clone(world.agent.as_ref().expect("no server is connected"));
    let done = tokio::task::spawn_blocking(move || agent.run_once()).await.unwrap().unwrap();
    assert_eq!(done, None, "no job was waiting");
}

#[when(regex = r#"^(\S+)'s link back to "([^"]+)" is opened in another browser$"#)]
async fn link_opened_elsewhere(world: &mut Weft, login: String, target: String) {
    let router = world.router.clone().expect("no server is connected");
    let github = world.github.clone().expect("no GitHub sign-in");
    let target = super::hosts::scoped_url(world, &target).await;
    let url = format!("http://{target}");
    let page = tokio::task::spawn_blocking(move || {
        let person = AtGitHub { github: &github, id: github_id(&login), login: &login, orgs: &[] };
        let mut first = Browser::new().resolving(".preview.test", &router);
        let link = first.visit_until(&url, Some(&person), |u| u.contains("/.weft/auth")).url;
        assert!(link.contains("grant="), "{link}");
        Browser::new().resolving(".preview.test", &router).visit(&link, None)
    })
    .await
    .unwrap();
    world.page = Some(page);
}

#[when(regex = r#"^that preview's cookie alone is sent to "([^"]+)" from another browser$"#)]
async fn cookie_sent_elsewhere(world: &mut Weft, target: String) {
    let signed_in = world.browser.take().expect("nobody opened a preview");
    let from = super::hosts::scoped_host(world, "feature-login--shop.preview.test").await;
    let target = super::hosts::scoped_url(world, &target).await;
    let to = target.split('/').next().unwrap_or_default().to_owned();
    let mut other = Browser::new().resolving(".preview.test", world.router.as_deref().unwrap());
    other.take_cookie(&signed_in, &from, &to, "weft_preview");
    world.browser = Some(other);
    open(world, &target, None).await;
}

#[when(regex = r#"^a program asks for "([^"]+)" with no session$"#)]
async fn a_program_asks(world: &mut Weft, target: String) {
    world.answer = Some(through_the_router(world, &target).await);
}

#[then(regex = r#"^it gets (\d+), saying "([^"]+)" and "([^"]+)"$"#)]
fn it_gets(world: &mut Weft, status: u16, first: String, second: String) {
    let (got, body) = world.answer.clone().expect("nothing was asked");
    assert!(got == status && body.contains(&first) && body.contains(&second), "{got}: {body}");
}
