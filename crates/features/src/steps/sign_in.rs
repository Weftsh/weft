//! `sign-in.feature`: the real CLI's `weft login` against the real control plane, with a scenario browser
//! that follows redirects and a fake GitHub that hands out codes.

use std::io::Write;
use std::sync::mpsc;

use cucumber::{given, then, when};
use weft_testkit::TempDir;

use crate::browser::{AtGitHub, Browser};
use crate::world::{Outcome, TOKEN, Weft};

/// Sends what the CLI writes as it writes it, so the scenario can read the sign-in address while the CLI
/// waits for the browser.
struct Streamed(mpsc::Sender<Vec<u8>>);

impl Write for Streamed {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        let _ = self.0.send(bytes.to_vec());
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// GitHub's numbers, made up but stable per login.
pub(crate) fn github_id(login: &str) -> u64 {
    weft_testkit::github_account(&weft_domain::GitHubLogin::parse(login).unwrap()).id()
}

fn config_dir(world: &mut Weft) -> String {
    world.config_dir.get_or_insert_with(|| TempDir::new("features-cli-config")).path().display().to_string()
}

/// `weft login`, its page opened in `browser` by whoever is `login` at GitHub. Nobody waits for a command whose answer the
/// browser was not given.
async fn log_in(world: &mut Weft, mut browser: Browser, login: String) -> Browser {
    let (api, dir) = (world.api.clone().expect("the control plane is not running"), config_dir(world));
    let github =
        std::sync::Arc::clone(world.github.as_ref().expect("the control plane has no GitHub sign-in"));
    let here = api.clone();
    let (sender, receiver) = mpsc::channel();
    let cli = std::thread::spawn(move || {
        let env = move |key: &str| match key {
            "WEFT_API_URL" => Some(api.clone()),
            "WEFT_CONFIG_DIR" => Some(dir.clone()),
            _ => None,
        };
        let mut err = Vec::new();
        let argv = ["weft", "login", "--no-browser"].map(str::to_owned);
        let code = weft_cli::run(argv, env, &mut std::io::empty(), &mut Streamed(sender), &mut err);
        (code, String::from_utf8_lossy(&err).into_owned())
    });
    let (page, outcome, browser) = tokio::task::spawn_blocking(move || {
        let mut printed = String::new();
        let url = loop {
            printed.push_str(&String::from_utf8_lossy(&receiver.recv().unwrap()));
            if let Some(line) = printed.lines().find(|l| l.trim_start().starts_with("http")) {
                break line.trim().to_owned();
            }
        };
        let person = AtGitHub { github: &github, id: github_id(&login), login: &login, orgs: &[] };
        let page = browser.visit(&url, Some(&person));
        if page.url.starts_with(&here) {
            assert!(!cli.is_finished(), "nobody answered it: {page:?}");
            return (page, None, browser);
        }
        // Everything the CLI printed after the address, now that it is done.
        let (code, stderr) = cli.join().unwrap();
        printed.extend(receiver.try_iter().map(|bytes| String::from_utf8_lossy(&bytes).into_owned()));
        (page, Some(Outcome { code, stdout: printed, stderr }), browser)
    })
    .await
    .unwrap();
    (world.page, world.login) = (Some(page), outcome);
    browser
}

#[given(regex = r"^(\S+) is signed in to a browser$")]
async fn signed_in_to_a_browser(world: &mut Weft, login: String) {
    let page =
        open_signed_in_page(world, "/v1/auth/github?next=/v1/auth/signed-in", Some(login.clone())).await;
    assert!(page.body.contains(&format!("<strong>{login}</strong>")), "{page:?}");
}

/// What the scenario's browser is shown at `path`, by whoever is `login` at GitHub.
async fn open_signed_in_page(world: &mut Weft, path: &str, login: Option<String>) -> crate::browser::Page {
    let (url, github) = (format!("{}{path}", world.api.clone().unwrap()), world.github.clone().unwrap());
    let mut browser = world.browser.take().unwrap_or_else(Browser::new);
    let (page, browser) = tokio::task::spawn_blocking(move || {
        let person = login.as_deref().map(|login| AtGitHub {
            github: &github,
            id: github_id(login),
            login,
            orgs: &[],
        });
        (browser.visit(&url, person.as_ref()), browser)
    })
    .await
    .unwrap();
    world.browser = Some(browser);
    page
}

#[when(regex = r"^`weft login` is confirmed in that browser and GitHub says it is (\S+)$")]
async fn confirmed_in_that_browser(world: &mut Weft, login: String) {
    let browser = world.browser.take().expect("nobody is signed in to a browser");
    world.browser = Some(log_in(world, browser, login).await);
}

#[then("the browser went to GitHub, which had them choose their account")]
fn chose_their_account(world: &mut Weft) {
    let page = world.page.as_ref().unwrap();
    assert!(page.via_github && world.browser.as_ref().unwrap().chose_account, "{page:?}");
}

#[then("`weft login` is still waiting, with no token")]
async fn still_waiting(world: &mut Weft) {
    assert!(world.login.is_none(), "{:?}", world.login);
    let outcome = with_saved_token(world, "weft whoami").await;
    assert_eq!(outcome.code, 4, "{outcome:?}");
}

#[then(regex = r"^(\S+) is still signed in to that browser$")]
async fn still_signed_in(world: &mut Weft, login: String) {
    let page = open_signed_in_page(world, "/v1/auth/signed-in", None).await;
    assert!(page.body.contains(&format!("<strong>{login}</strong>")), "{page:?}");
}

#[when(regex = r"^(\S+) runs `weft login` and signs in with GitHub in the browser$")]
async fn runs_weft_login(world: &mut Weft, login: String) {
    log_in(world, Browser::new(), login).await;
}

#[given(regex = r"^(\S+) ran `weft login` and signed in with GitHub in the browser$")]
async fn ran_weft_login(world: &mut Weft, login: String) {
    log_in(world, Browser::new(), login).await;
    let outcome = world.login.as_ref().unwrap();
    assert_eq!(outcome.code, 0, "{outcome:?}");
}

#[then(expr = "`weft login` says {string}")]
fn weft_login_says(world: &mut Weft, text: String) {
    let outcome = world.login.as_ref().expect("nobody ran `weft login`");
    assert!(outcome.code == 0 && outcome.stdout.contains(&text), "{outcome:?}");
}

#[then(expr = "`weft login` fails, saying {string}")]
fn weft_login_fails(world: &mut Weft, text: String) {
    let outcome = world.login.as_ref().expect("nobody ran `weft login`");
    assert!(outcome.code != 0 && outcome.stderr.contains(&text), "{outcome:?}");
}

#[then(expr = "the browser is told {string}")]
fn the_browser_is_told(world: &mut Weft, text: String) {
    let page = world.page.as_ref().expect("no browser was used");
    assert!(page.body.contains(&text), "{page:?}");
}

/// Runs `weft` with the token `weft login` kept, and nothing else.
async fn with_saved_token(world: &mut Weft, command: &str) -> Outcome {
    let argv: Vec<String> = command.split_whitespace().map(str::to_owned).collect();
    let (api, dir) = (world.api.clone(), config_dir(world));
    tokio::task::spawn_blocking(move || {
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let env = move |key: &str| match key {
            "WEFT_API_URL" => api.clone(),
            "WEFT_CONFIG_DIR" => Some(dir.clone()),
            _ => None,
        };
        let code = weft_cli::run(argv, env, &mut std::io::empty(), &mut out, &mut err);
        Outcome {
            code,
            stdout: String::from_utf8_lossy(&out).into(),
            stderr: String::from_utf8_lossy(&err).into(),
        }
    })
    .await
    .unwrap()
}

#[then(regex = r#"^`(weft [^`]+)` with their saved token says "([^"]+)"$"#)]
async fn saved_token_says(world: &mut Weft, command: String, text: String) {
    let outcome = with_saved_token(world, &command).await;
    assert!(outcome.code == 0 && outcome.stdout.contains(&text), "{outcome:?}");
}

#[then(regex = r#"^`(weft [^`]+)` with their saved token does not say "([^"]+)"$"#)]
async fn saved_token_does_not_say(world: &mut Weft, command: String, text: String) {
    let outcome = with_saved_token(world, &command).await;
    assert!(outcome.code == 0 && !outcome.stdout.contains(&text), "{outcome:?}");
}

#[given(regex = r"^(\S+) is a member of another team$")]
async fn member_of_another_team(world: &mut Weft, login: String) {
    let state = world.control_plane.as_ref().expect("the control plane is not running");
    let other = weft_domain::TeamId::parse("team_other").unwrap();
    state.accounts().add_member(&other, &login).await.unwrap();
}

#[given(regex = r"^`(weft [^`]+)` with their saved token succeeds$")]
#[then(regex = r"^`(weft [^`]+)` with their saved token succeeds$")]
async fn saved_token_succeeds(world: &mut Weft, command: String) {
    let outcome = with_saved_token(world, &command).await;
    assert_eq!(outcome.code, 0, "{outcome:?}");
}

#[then(regex = r"^`(weft [^`]+)` with their saved token fails with exit code (\d+)$")]
async fn saved_token_fails(world: &mut Weft, command: String, code: i32) {
    let outcome = with_saved_token(world, &command).await;
    assert_eq!(outcome.code, code, "{outcome:?}");
}

/// Two teams may both name a project the same: free hosts carry a scope from the project id (decision 0195).
#[then(regex = r#"^their "([^"]+)" and this team's "([^"]+)" have different free hosts$"#)]
async fn different_free_hosts(world: &mut Weft, theirs: String, ours: String) {
    let ours = super::projects::weft(world, &format!("weft --json projects get {ours}"), TOKEN).await;
    let theirs = with_saved_token(world, &format!("weft --json projects get {theirs}")).await;
    assert_eq!((ours.code, theirs.code), (0, 0), "ours={ours:?} theirs={theirs:?}");
    let ours_url = serde_json::from_str::<serde_json::Value>(&ours.stdout)
        .ok()
        .and_then(|v| v["url"].as_str().map(str::to_owned));
    let theirs_url = serde_json::from_str::<serde_json::Value>(&theirs.stdout)
        .ok()
        .and_then(|v| v["url"].as_str().map(str::to_owned));
    let (Some(ours_url), Some(theirs_url)) = (ours_url, theirs_url) else {
        panic!("missing url: ours={ours:?} theirs={theirs:?}");
    };
    assert_ne!(ours_url, theirs_url, "both teams got {ours_url}");
    for url in [&ours_url, &theirs_url] {
        assert!(
            url.contains("-") && url.contains(".weft.test") && !url.contains("://shop.weft.test"),
            "expected a scoped free host, got {url}"
        );
    }
}

#[when(regex = r"^a sign-in is started in one browser and GitHub sends (\S+) back to another$")]
async fn started_in_one_browser(world: &mut Weft, login: String) {
    let api = world.api.clone().unwrap();
    let github = std::sync::Arc::clone(world.github.as_ref().unwrap());
    let page = tokio::task::spawn_blocking(move || {
        let person = AtGitHub { github: &github, id: github_id(&login), login: &login, orgs: &[] };
        let back = Browser::new().start_at_github(&format!("{api}/v1/auth/github"), &person);
        Browser::new().arrive(&back)
    })
    .await
    .unwrap();
    world.page = Some(page);
}

#[then(expr = "the other browser is refused with {string}")]
fn the_other_browser_is_refused(world: &mut Weft, text: String) {
    let page = world.page.as_ref().unwrap();
    assert!(page.status == 400 && page.body.contains(&text), "{page:?}");
}

#[when(expr = "a browser starts signing in with next {string}")]
fn starts_with_next(world: &mut Weft, next: String) {
    world.next = Some(next);
}

#[when(regex = r"^(\S+) signs in with GitHub in that browser$")]
async fn signs_in_in_that_browser(world: &mut Weft, login: String) {
    let next = world.next.clone().unwrap_or_default();
    let encoded: String = next.bytes().map(|b| format!("%{b:02X}")).collect();
    let url = format!("{}/v1/auth/github?next={encoded}", world.api.clone().unwrap());
    let github = std::sync::Arc::clone(world.github.as_ref().unwrap());
    let page = tokio::task::spawn_blocking(move || {
        let person = AtGitHub { github: &github, id: github_id(&login), login: &login, orgs: &[] };
        Browser::new().visit(&url, Some(&person))
    })
    .await
    .unwrap();
    world.page = Some(page);
}

#[then("the browser ends up on this control plane's own page")]
fn ends_up_at_home(world: &mut Weft) {
    let (page, api) = (world.page.as_ref().unwrap(), world.api.as_ref().unwrap());
    // On this control plane, at its dashboard: a sign-in that names nowhere, or somewhere else, lands there.
    let rest = page.url.strip_prefix(api.as_str()).unwrap_or("elsewhere");
    assert!(rest == "/" || rest.is_empty(), "{page:?}");
    assert!(!page.body.contains("Signed in with GitHub as"), "{page:?}");
}
