//! The code held to `specs/tla/AskedAtGitHub.tla`: its steps, and what each of its broken versions would let through.
//! GitHub may name anybody, a browser may come back again with whatever it has seen, and time runs out and people leave
//! at any moment, also while the control plane is at work.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::http::Method;
use weft_adapter_fakes::{FakeGitHub, ManualClock};
use weft_domain::asked_at_github::CliAsked;
use weft_ports::Clock;

use super::*;
use crate::http::oauth::tests::{Answer, browser, code_in, send as ask};
use crate::http::pages::form_field;
use crate::http::router;
use crate::http::tests::{State as App, state};

const CLI: &str =
    "port=50123&state=abcdef0123456789abcd&challenge=E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM";
const BACK: &str = "http://127.0.0.1:50123/callback?state=abcdef0123456789abcd&login=octocat&code=";

/// Where a page goes on to by itself.
pub(in crate::http) fn goes_on_to(page: &Answer) -> String {
    let refresh = page.headers.get(header::REFRESH).map(|v| v.to_str().unwrap()).unwrap_or_default();
    refresh.split_once("url=").map(|(_, to)| to.to_owned()).unwrap_or_default()
}

/// A browser that is at GitHub with one request.
pub(in crate::http) struct Away {
    /// Its cookies, with the request's own.
    pub(in crate::http) jar: String,
    pub(in crate::http) state: String,
    challenge: String,
}

impl Away {
    /// The browser holding `jar`, sent on by the page `sent`.
    pub(in crate::http) async fn to_github(app: &Router, jar: &str, sent: &Answer) -> Self {
        assert_eq!(sent.status, StatusCode::OK, "{}", sent.body);
        let kept = sent.headers[header::SET_COOKIE].to_str().unwrap().split(';').next().unwrap();
        let jar = format!("{jar}; {kept}");
        let to = ask(app, Method::GET, &goes_on_to(sent), &[("cookie", &jar)], "").await.location();
        let (github, query) = to.split_once('?').unwrap();
        assert!(github.ends_with("/login/oauth/authorize"), "{to}");
        let said = |name: &str| form_field(query, name).unwrap();
        assert_eq!(said("prompt"), "select_account");
        Self { jar, state: said("state"), challenge: said("code_challenge") }
    }

    /// GitHub's answer to this request, naming `(id, login)`.
    pub(in crate::http) fn named(&self, github: &FakeGitHub, (id, login): (u64, &str)) -> String {
        let code = github.sign_in_as(id, login, &[], &[]).unwrap();
        github.asked_with(&code, &self.challenge, pkce_challenge);
        code
    }

    pub(in crate::http) async fn back(&self, app: &Router, code: &str) -> Answer {
        self.back_with(app, &self.jar, &self.state, code).await
    }

    /// As `back`, with what the browser holds and brings: the CLI's address in the redirect it ends at, once granted.
    async fn back_with(&self, app: &Router, jar: &str, state: &str, code: &str) -> Answer {
        let page = self.returned(app, jar, state, code).await;
        let on = goes_on_to(&page);
        if on.is_empty() {
            return page;
        }
        // First, as it takes the place of the one by its name.
        let jar = format!("{}; {jar}", page.headers[header::SET_COOKIE].to_str().unwrap());
        ask(app, Method::GET, &on, &[("cookie", &jar)], "").await
    }

    /// The page GitHub's answer ends at.
    async fn returned(&self, app: &Router, jar: &str, state: &str, code: &str) -> Answer {
        let back = format!("{CALLBACK}?code={code}&state={state}");
        ask(app, Method::GET, &back, &[("cookie", jar)], "").await
    }
}

/// Where the browser holding `jar` ends up once GitHub names `who` for the request the page `sent` is of.
pub(in crate::http) async fn confirmed_at_github(
    app: &Router,
    github: &FakeGitHub,
    jar: &str,
    sent: &Answer,
    who: (u64, &str),
) -> String {
    let away = Away::to_github(app, jar, sent).await;
    away.back(app, &away.named(github, who)).await.location()
}

/// `login` as `browser` signs them in.
pub(in crate::http) fn person(login: &str) -> (u64, &str) {
    (weft_testkit::github_account(&weft_domain::GitHubLogin::parse(login).unwrap()).id(), login)
}

/// A control plane, its GitHub, and the browser octocat, a member, is signed in to.
pub(in crate::http) struct World {
    pub(in crate::http) state: App,
    pub(in crate::http) app: Router,
    pub(in crate::http) github: Arc<FakeGitHub>,
    pub(in crate::http) jar: String,
}

impl World {
    pub(in crate::http) async fn at(clock: impl Clock + 'static) -> Self {
        let github = Arc::new(FakeGitHub::default());
        let mut state = state().with_github(Arc::clone(&github));
        state.clock = Arc::new(clock);
        let jar = browser(&state, "octocat", true).await;
        browser(&state, "monalisa", true).await;
        Self { app: router(state.clone()), state, github, jar }
    }

    pub(in crate::http) async fn new() -> Self {
        Self::at(ManualClock::at(1_000_000)).await
    }

    /// The page's button, pressed.
    async fn press(&self, form: &str) -> Answer {
        let from_here = [("cookie", self.jar.as_str()), ("origin", "http://cp.weft.test")];
        ask(&self.app, Method::POST, "/v1/auth/cli", &from_here, form).await
    }

    async fn away(&self) -> Away {
        Away::to_github(&self.app, &self.jar, &self.press(CLI).await).await
    }
}

/// Nothing was granted, and the page says why and what to do.
pub(in crate::http) fn assert_refused(answer: &Answer, status: StatusCode, why: &str) {
    assert_eq!(answer.status, status, "{}", answer.body);
    assert!(answer.body.contains(why) && answer.body.contains("again"), "{}", answer.body);
    assert_eq!((goes_on_to(answer), answer.location()), Default::default());
    assert!(!answer.body.contains("127.0.0.1") && !answer.body.contains("wbt_"), "{}", answer.body);
    assert!(!answer.headers.contains_key(header::SET_COOKIE), "the session and the request stay");
}

/// "session": asks GitHub nothing. The session here was made at the very moment of the press.
#[tokio::test]
async fn a_session_alone_gets_no_code_and_no_token_however_new_it_is() {
    let world = World::new().await;
    for form in [CLI, "port=50123&state=abcdef0123456789abcd"] {
        let page = world.press(form).await;
        assert_eq!(page.status, StatusCode::OK);
        assert_eq!(page.headers[header::CACHE_CONTROL], "no-store");
        assert_eq!(page.location(), "");
        assert!(goes_on_to(&page).starts_with("/v1/auth/github/confirm?request=asked_"), "{}", page.body);
        for held in ["127.0.0.1", "wbt_", "code=", "github.test"] {
            assert!(!page.body.contains(held), "a script on a page of ours reads this: {}", page.body);
        }
        let to = confirmed_at_github(&world.app, &world.github, &world.jar, &page, person("octocat")).await;
        assert!(to.starts_with("http://127.0.0.1:50123/callback?"), "{to}");
        assert_eq!(to.contains("&token=wbt_"), form != CLI, "an older CLI takes its token: {to}");
    }
}

/// A script on a page of ours reads another in a window it opened: the code, or an older CLI's token, is in none.
#[tokio::test]
async fn no_page_of_ours_holds_what_the_cli_is_answered() {
    let world = World::new().await;
    for form in [CLI, "port=50123&state=abcdef0123456789abcd"] {
        let away = Away::to_github(&world.app, &world.jar, &world.press(form).await).await;
        let code = away.named(&world.github, person("octocat"));
        let page = away.returned(&world.app, &away.jar, &away.state, &code).await;
        let on = goes_on_to(&page);
        assert!(on.starts_with("/v1/auth/github/confirmed?request=asked_"), "{on} {}", page.body);
        for held in ["127.0.0.1", "50123", "wbt_", "code=", "token"] {
            assert!(!page.body.contains(held) && !on.contains(held), "{held}: {on} {}", page.body);
        }
        let kept = page.headers[header::SET_COOKIE].to_str().unwrap();
        assert!(kept.contains("; HttpOnly") && !kept.contains("wbt_"), "{kept}");
        let nobodys = ask(&world.app, Method::GET, &on, &[("cookie", &world.jar)], "").await;
        assert_refused(&nobodys, StatusCode::BAD_REQUEST, "another browser");
        let sent = ask(&world.app, Method::GET, &on, &[("cookie", kept)], "").await;
        assert_eq!((sent.status, sent.body.as_str()), (StatusCode::SEE_OTHER, ""));
        assert!(sent.location().starts_with("http://127.0.0.1:50123/callback?"), "{}", sent.location());
        assert!(sent.headers[header::SET_COOKIE].to_str().unwrap().contains("Max-Age=0"), "taken once");
    }
}

/// "anyone": does not compare whom GitHub named.
#[tokio::test]
async fn only_the_account_that_asked_confirms_whatever_its_login_is_by_now() {
    let world = World::new().await;
    let away = world.away().await;
    let (octocats, _) = person("octocat");
    for (id, login) in [person("monalisa"), (octocats + 1, "octocat")] {
        let answer = away.back(&world.app, &away.named(&world.github, (id, login))).await;
        let why = format!("octocat asked, and GitHub says that you are {login}.");
        assert_refused(&answer, StatusCode::FORBIDDEN, &why);
    }
    let signed_in = ask(&world.app, Method::GET, "/v1/auth/signed-in", &[("cookie", &world.jar)], "").await;
    assert!(signed_in.body.contains("<strong>octocat</strong>"), "{}", signed_in.body);
    // What was refused took nothing from whoever asked.
    let granted = away.back(&world.app, &away.named(&world.github, (octocats, "octocat"))).await;
    assert!(granted.location().starts_with(BACK), "{}", granted.body);
    assert_eq!(granted.headers[header::CACHE_CONTROL], "no-store");
}

/// "looking": looks the nonce up and keeps it later. GitHub gave a code for each return, so only the nonce tells them
/// apart.
#[tokio::test]
async fn one_yes_grants_once_also_when_the_browser_comes_back_twice_at_the_same_moment() {
    let world = World::new().await;
    for _ in 0..20 {
        let away = world.away().await;
        let codes = [(); 2].map(|()| away.named(&world.github, person("octocat")));
        let (a, b) = tokio::join!(away.back(&world.app, &codes[0]), away.back(&world.app, &codes[1]));
        let (granted, refused): (Vec<_>, Vec<_>) =
            [a, b].into_iter().partition(|answer| answer.location().starts_with(BACK));
        assert_eq!(granted.len(), 1);
        assert_refused(&refused[0], StatusCode::CONFLICT, "used already");
        let later = away.back(&world.app, &away.named(&world.github, person("octocat"))).await;
        assert_refused(&later, StatusCode::CONFLICT, "used already");
    }
}

/// "who": takes a yes for a person's yes, to whatever comes with it.
#[tokio::test]
async fn githubs_answer_to_one_request_is_none_to_another() {
    let world = World::new().await;
    let (one, other) = (world.away().await, world.away().await);
    let jar = format!("{}; {}", one.jar, other.jar);
    let others = other.named(&world.github, person("octocat"));
    let paired = one.back_with(&world.app, &jar, &one.state, &others).await;
    assert_refused(&paired, StatusCode::BAD_REQUEST, "GitHub did not confirm it");
    // Nor is one request's `state` the other's.
    let (nonce, _) = one.state.rsplit_once('.').unwrap();
    let mixed = format!("{nonce}.{}", other.challenge);
    let code = one.named(&world.github, person("octocat"));
    let answer = one.back_with(&world.app, &jar, &mixed, &code).await;
    assert_refused(&answer, StatusCode::BAD_REQUEST, "another browser");
}

#[tokio::test]
async fn what_was_sealed_for_something_else_or_changed_on_the_way_is_refused() {
    let world = World::new().await;
    let away = world.away().await;
    let (rest, sealed) = away.jar.rsplit_once('=').unwrap();
    let asked: AskedAtGitHub = codes::ASKED.open(&world.state, sealed).unwrap();
    let mut changed = sealed.to_owned();
    changed.replace_range(20..21, if &sealed[20..21] == "A" { "B" } else { "A" });
    let of_another_kind = [codes::CLI, codes::MCP, codes::CONFIRMS, codes::ANSWERED]
        .map(|kind| kind.seal(&world.state, &asked));
    for planted in of_another_kind.into_iter().chain([changed, String::new()]) {
        let code = away.named(&world.github, person("octocat"));
        let jar = format!("{rest}={planted}");
        let answer = away.back_with(&world.app, &jar, &away.state, &code).await;
        assert_refused(&answer, StatusCode::BAD_REQUEST, "another browser");
    }
}

/// Kept under another name, with a `state` to match, a request that was granted would have a nonce nobody has taken.
#[tokio::test]
async fn a_request_that_was_granted_is_not_granted_again_under_another_name() {
    let world = World::new().await;
    let away = world.away().await;
    let octocat = || away.named(&world.github, person("octocat"));
    assert!(away.back(&world.app, &octocat()).await.location().starts_with(BACK));
    let sealed = away.jar.rsplit_once('=').unwrap().1;
    let renamed = format!("{}; weft_asked_asked_99={sealed}", world.jar);
    let state = format!("asked.asked_99.{}", away.challenge);
    let answer = away.back_with(&world.app, &renamed, &state, &octocat()).await;
    assert_refused(&answer, StatusCode::BAD_REQUEST, "another browser");
}

#[tokio::test]
async fn a_state_this_browser_did_not_start_with_is_refused() {
    let world = World::new().await;
    let away = world.away().await;
    for state in ["asked.", "asked.x", "asked.asked_1.x", "asked..", &format!("{}x", away.state)] {
        let code = away.named(&world.github, person("octocat"));
        let answer = away.back_with(&world.app, &away.jar, state, &code).await;
        assert_refused(&answer, StatusCode::BAD_REQUEST, "another browser");
    }
    let code = away.named(&world.github, person("octocat"));
    let elsewhere = away.back_with(&world.app, &world.jar, &away.state, &code).await;
    assert_refused(&elsewhere, StatusCode::BAD_REQUEST, "another browser");
    let nobodys = ask(&world.app, Method::GET, "/v1/auth/github/confirm?request=asked_9", &[], "").await;
    assert_refused(&nobodys, StatusCode::BAD_REQUEST, "another browser");
}

/// "one": the browser keeps the newest request alone.
#[tokio::test]
async fn a_request_in_another_tab_and_a_plain_sign_in_take_no_ones_place() {
    let world = World::new().await;
    let (first, second) = (world.away().await, world.away().await);
    let sign_in = ask(&world.app, Method::GET, "/v1/auth/github", &[], "").await;
    let plain = sign_in.headers[header::SET_COOKIE].to_str().unwrap().split(';').next().unwrap().to_owned();
    let jar = format!("{}; {}; {plain}", first.jar, second.jar);
    for away in [&second, &first] {
        let code = away.named(&world.github, person("octocat"));
        let answer = away.back_with(&world.app, &jar, &away.state, &code).await;
        assert!(answer.location().starts_with(BACK), "{}", answer.body);
    }
}

#[tokio::test]
async fn after_ten_minutes_it_has_run_out() {
    let clock = Arc::new(ManualClock::at(1_000_000));
    let world = World::at(Arc::clone(&clock)).await;
    let (in_time, late) = (world.away().await, world.away().await);
    let page = world.press(CLI).await;
    clock.advance(Duration::from_millis(599_999));
    let answer = in_time.back(&world.app, &in_time.named(&world.github, person("octocat"))).await;
    assert!(answer.location().starts_with(BACK), "{}", answer.body);
    clock.advance(Duration::from_millis(1));
    let answer = late.back(&world.app, &late.named(&world.github, person("octocat"))).await;
    assert_refused(&answer, StatusCode::GONE, "longer than ten minutes");
    let kept = page.headers[header::SET_COOKIE].to_str().unwrap().split(';').next().unwrap();
    let on = ask(&world.app, Method::GET, &goes_on_to(&page), &[("cookie", kept)], "").await;
    assert_refused(&on, StatusCode::GONE, "longer than ten minutes");
}

pub(in crate::http) type Happens = Box<dyn FnOnce(&ManualClock) + Send>;

/// A clock during whose `n`th reading something happens, so it happens at each moment the control plane could notice.
#[derive(Default)]
pub(in crate::http) struct Meanwhile {
    pub(in crate::http) read: AtomicUsize,
    pub(in crate::http) then: Mutex<Option<(usize, Happens)>>,
    pub(in crate::http) clock: Option<ManualClock>,
}

impl Clock for Meanwhile {
    fn now(&self) -> Timestamp {
        let read = self.read.fetch_add(1, Ordering::SeqCst) + 1;
        let clock = self.clock.as_ref().unwrap();
        let due = self.then.lock().unwrap().take_if(|(at, _)| *at == read);
        if let Some((_, happens)) = due {
            happens(clock);
        }
        clock.now()
    }
}

/// "early": looks at the team and the time before it takes the nonce, and not again.
#[tokio::test]
async fn nothing_is_granted_once_time_ran_out_or_the_person_left_at_any_moment_of_the_return() {
    let clock = Arc::new(Meanwhile { clock: Some(ManualClock::at(1_000_000)), ..Meanwhile::default() });
    let world = World::at(Arc::clone(&clock)).await;
    let away = world.away().await;
    let code = away.named(&world.github, person("octocat"));
    clock.read.store(0, Ordering::SeqCst);
    let undisturbed = away.back(&world.app, &code).await;
    assert!(undisturbed.location().starts_with(BACK), "{}", undisturbed.body);
    let readings = clock.read.load(Ordering::SeqCst);
    assert!(readings >= 3, "before the nonce, as it is taken, and after: {readings}");
    for at in 1..=readings {
        for leaves in [true, false] {
            let away = world.away().await;
            let code = away.named(&world.github, person("octocat"));
            let state = world.state.clone();
            let happens = move |clock: &ManualClock| {
                if leaves {
                    let off = async { state.accounts().remove_member(&TeamId::first(), "octocat").await };
                    weft_testkit::block_on(off).unwrap();
                } else {
                    clock.advance(Duration::from_secs(ASKED_SECONDS));
                }
            };
            clock.read.store(0, Ordering::SeqCst);
            *clock.then.lock().unwrap() = Some((at, Box::new(happens)));
            let answer = away.back(&world.app, &code).await;
            assert!(clock.then.lock().unwrap().is_none(), "it happened");
            let (status, why) = if leaves {
                (StatusCode::FORBIDDEN, "no longer on the team")
            } else {
                (StatusCode::GONE, "longer than ten minutes")
            };
            assert_refused(&answer, status, why);
            world.state.accounts().add_member(&TeamId::first(), "octocat").await.unwrap();
        }
    }
}

/// A crash after the nonce was taken loses that request, and the same asked again is granted.
#[tokio::test]
async fn what_a_crash_cut_off_can_be_asked_again() {
    let world = World::new().await;
    let away = world.away().await;
    let (nonce, _) = request_of(Some(&away.state)).unwrap().split_once('.').unwrap();
    assert!(codes::ASKED.use_up(&world.state, nonce).await.unwrap());
    let lost = away.back(&world.app, &away.named(&world.github, person("octocat"))).await;
    assert_refused(&lost, StatusCode::CONFLICT, "used already");
    let again = world.away().await;
    let granted = again.back(&world.app, &again.named(&world.github, person("octocat"))).await;
    assert!(code_in(&granted.location()).len() > 40, "{}", granted.body);
}

/// The next kind of request is sealed beside this one: what is asked comes back as it was.
#[test]
fn what_is_asked_is_sealed_with_its_kind() {
    let cli = CliAsked { port: 50_123, state: "s".to_owned(), challenge: None };
    let sealed = serde_json::to_value(AskedFor::Cli(cli)).unwrap();
    assert_eq!(sealed["cli"]["port"], 50_123);
}
