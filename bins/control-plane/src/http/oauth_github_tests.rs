//! An MCP client let do everything its person can, held to `specs/tla/AskedAtGitHub.tla` as `weft login` is
//! (`asked_at_github_tests.rs`, which tries what is the same for every kind of request): the model's broken versions, and
//! what is this request's own: who hears of a refusal, what was on the page, and how much a cookie holds.

use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use axum::http::{Method, StatusCode, header};
use serde_json::{Value, json};
use weft_adapter_crypto::XChaChaSealer;
use weft_adapter_fakes::{ManualClock, TestSealer};
use weft_domain::asked_at_github::ASKED_SECONDS;
use weft_domain::{TeamId, base64url};
use weft_ports::Sealer;

use super::asked_at_github::tests::{Away, Meanwhile, World, assert_refused, goes_on_to, person};
use super::codes;
use super::oauth::tests::{
    Answer, REDIRECT, VERIFIER, asking, browser, choose, code_in, exchange, register, send,
};
use super::tests::authed;

const FULL: &str = "access=full&decision=allow";

/// A program on octocat's computer that asks to be let in.
struct Program {
    id: String,
    asks: String,
}

impl Program {
    async fn of(world: &World) -> Self {
        let id = register(&world.app, "Claude Code", &["http://127.0.0.1/callback"]).await;
        let asks = asking(&id, REDIRECT, "its-own-state");
        Self { id, asks }
    }

    /// Octocat's browser at GitHub, once they let it do everything.
    async fn away(&self, world: &World) -> Away {
        let sent = choose(&world.app, &world.jar, &self.asks, FULL).await;
        Away::to_github(&world.app, &world.jar, &sent).await
    }

    /// The token it is handed for the code in `location`.
    async fn token(&self, world: &World, location: &str) -> Answer {
        exchange(&world.app, &code_in(location), &self.id, REDIRECT, VERIFIER).await
    }
}

async fn back(world: &World, away: &Away) -> Answer {
    away.back(&world.app, &away.named(&world.github, person("octocat"))).await
}

/// What every answer to the client ends with: who answered (RFC 9207), and its own state.
const SAID: &str = "&iss=http%3A%2F%2Fcp.weft.test&state=its-own-state";

/// The client was handed a code, beside who gave it and its own state.
fn handed(answer: &Answer) -> bool {
    let to = answer.location();
    to.starts_with(&format!("{REDIRECT}?code=")) && to.ends_with(SAID)
}

/// "session": asks GitHub nothing.
#[tokio::test]
async fn a_session_alone_lets_no_client_do_everything_and_github_naming_the_same_person_does() {
    let world = World::new().await;
    let program = Program::of(&world).await;
    let page = choose(&world.app, &world.jar, &program.asks, FULL).await;
    assert_eq!((page.status, page.location()), (StatusCode::OK, String::new()));
    assert_eq!(page.headers[header::CACHE_CONTROL], "no-store");
    assert!(goes_on_to(&page).starts_with("/v1/auth/github/confirm?request=asked_"), "{}", page.body);
    for held in ["127.0.0.1", "code=", "its-own-state", "github.test"] {
        assert!(!page.body.contains(held), "a script on a page of ours reads this: {}", page.body);
    }
    let away = Away::to_github(&world.app, &world.jar, &page).await;
    let answer = back(&world, &away).await;
    assert!(handed(&answer), "{} {}", answer.location(), answer.body);
    assert_eq!(answer.headers[header::CACHE_CONTROL], "no-store");
    let token = program.token(&world, &answer.location()).await;
    assert_eq!((token.status, &token.json()["scope"]), (StatusCode::OK, &json!("team")), "{}", token.body);
    let bearer = format!("Bearer {}", token.json()["access_token"].as_str().unwrap());
    let me = send(&world.app, Method::GET, "/v1/me", &[("authorization", &bearer)], "").await;
    assert_eq!(me.json()["login"], "octocat");
}

/// One yes grants once: the answer a browser keeps for a minute, taken twice, holds one code.
#[tokio::test]
async fn the_answer_taken_again_is_the_same_code_and_one_code_makes_one_token() {
    let world = World::new().await;
    let program = Program::of(&world).await;
    let away = program.away(&world).await;
    let code = away.named(&world.github, person("octocat"));
    let returned = format!("/v1/auth/github/callback?code={code}&state={}", away.state);
    let page = send(&world.app, Method::GET, &returned, &[("cookie", &away.jar)], "").await;
    let kept = page.headers[header::SET_COOKIE].to_str().unwrap();
    for held in ["127.0.0.1", "code=", "its-own-state"] {
        assert!(!page.body.contains(held) && !kept.contains(held), "{held}: {kept} {}", page.body);
    }
    let mut answers = Vec::new();
    for _ in 0..2 {
        let sent = send(&world.app, Method::GET, &goes_on_to(&page), &[("cookie", kept)], "").await;
        assert_eq!((sent.status, sent.body.as_str()), (StatusCode::SEE_OTHER, ""));
        answers.push(program.token(&world, &sent.location()).await);
    }
    assert_eq!(answers[0].status, StatusCode::OK, "{}", answers[0].body);
    assert_eq!(answers[1].json()["error"], "invalid_grant", "{}", answers[1].body);
}

/// The answer kept while a new release started: a code as the release before wrote it, with the person beside the rest.
#[tokio::test]
async fn an_answer_the_release_before_kept_says_to_start_again() {
    let world = World::new().await;
    let program = Program::of(&world).await;
    let away = program.away(&world).await;
    let code = away.named(&world.github, person("octocat"));
    let returned = format!("/v1/auth/github/callback?code={code}&state={}", away.state);
    let page = send(&world.app, Method::GET, &returned, &[("cookie", &away.jar)], "").await;
    let kept = page.headers[header::SET_COOKIE].to_str().unwrap();
    let (name, sealed) = kept.split(';').next().unwrap().split_once('=').unwrap();
    let mut answered: Value = codes::ANSWERED.open(&world.state, sealed).unwrap();
    let sends = async |answered: &Value| {
        let jar = format!("{name}={}", codes::ANSWERED.seal(&world.state, answered));
        send(&world.app, Method::GET, &goes_on_to(&page), &[("cookie", &jar)], "").await
    };
    assert!(handed(&sends(&answered).await), "sealed again as it was, it is taken");
    let code = answered["to"]["code"].as_object_mut().unwrap();
    let whom = code.remove("whom").unwrap();
    code.extend(whom["person"].as_object().unwrap().clone());
    let answer = sends(&answered).await;
    assert_refused(&answer, StatusCode::BAD_REQUEST, "Start again from where you began.");
}

#[tokio::test]
async fn reading_and_saying_no_answer_at_once_and_reading_reaches_no_variable() {
    let world = World::new().await;
    let program = Program::of(&world).await;
    let shop = json!({"name": "shop", "repo": "acme/shop"});
    assert_eq!(authed(&world.app, Method::POST, "/v1/projects", Some(shop)).await.0, StatusCode::CREATED);
    let shop = world.state.projects().get(&TeamId::first(), "shop").await.unwrap().id;
    for fields in ["access=read".to_owned(), format!("access=some&project={shop}")] {
        let fields = format!("{fields}&decision=allow");
        let answer = choose(&world.app, &world.jar, &program.asks, &fields).await;
        assert!(handed(&answer) && !answer.headers.contains_key(header::SET_COOKIE), "{}", answer.body);
        let token = program.token(&world, &answer.location()).await.json();
        assert_eq!(token["scope"], "read", "{token}");
        let bearer = format!("Bearer {}", token["access_token"].as_str().unwrap());
        let as_it = [("authorization", bearer.as_str())];
        let read = send(&world.app, Method::GET, "/v1/projects/shop", &as_it, "").await;
        assert_eq!(read.status, StatusCode::OK, "{}", read.body);
        let variables = send(&world.app, Method::GET, "/v1/projects/shop/env", &as_it, "").await;
        assert_eq!(variables.status, StatusCode::FORBIDDEN, "{}", variables.body);
    }
    for fields in ["access=full&decision=deny", "access=read&decision=deny", "decision=deny"] {
        let to = choose(&world.app, &world.jar, &program.asks, fields).await.location();
        assert!(to.starts_with(&format!("{REDIRECT}?error=access_denied&")), "{fields}: {to}");
    }
}

/// "anyone", "looking" and time: refused on a page of ours, and the client hears nothing.
#[tokio::test]
async fn somebody_else_a_second_return_and_a_late_one_send_the_client_nothing() {
    let clock = Arc::new(ManualClock::at(1_000_000));
    let world = World::at(Arc::clone(&clock)).await;
    let program = Program::of(&world).await;
    let away = program.away(&world).await;
    let (octocats, _) = person("octocat");
    for (id, login) in [person("monalisa"), (octocats + 1, "octocat")] {
        let answer = away.back(&world.app, &away.named(&world.github, (id, login))).await;
        let why = format!("octocat asked, and GitHub says that you are {login}.");
        assert_refused(&answer, StatusCode::FORBIDDEN, &why);
        assert!(answer.body.contains("Start again from the program."), "{}", answer.body);
    }
    // Two at the same moment, each with an answer of GitHub's own: one is handed a code.
    let (a, b) = tokio::join!(back(&world, &away), back(&world, &away));
    let (granted, refused): (Vec<_>, Vec<_>) = [a, b].into_iter().partition(handed);
    assert_eq!(granted.len(), 1);
    assert_refused(&refused[0], StatusCode::CONFLICT, "used already");
    assert_refused(&back(&world, &away).await, StatusCode::CONFLICT, "used already");

    let late = program.away(&world).await;
    clock.advance(Duration::from_secs(ASKED_SECONDS));
    assert_refused(&back(&world, &late).await, StatusCode::GONE, "longer than ten minutes");
}

/// "who": GitHub's yes to `weft login` is none to a client, nor the other way round, by the same person in one browser.
#[tokio::test]
async fn a_yes_to_the_command_line_is_none_to_a_client() {
    let world = World::new().await;
    let program = Program::of(&world).await;
    let mut client = program.away(&world).await;
    let form = "port=50124&state=abcdef0123456789abcd";
    let from_here = [("cookie", world.jar.as_str()), ("origin", "http://cp.weft.test")];
    let sent = send(&world.app, Method::POST, "/v1/auth/cli", &from_here, form).await;
    let mut cli = Away::to_github(&world.app, &world.jar, &sent).await;
    let both = format!("{}; {}", client.jar, cli.jar);
    (client.jar, cli.jar) = (both.clone(), both);
    for (asked, other) in [(&client, &cli), (&cli, &client)] {
        let others = other.named(&world.github, person("octocat"));
        let answer = asked.back(&world.app, &others).await;
        assert_refused(&answer, StatusCode::BAD_REQUEST, "GitHub did not confirm it");
    }
    assert!(handed(&back(&world, &client).await), "neither took the other's place");
}

/// `away`'s cookie, with what is sealed in it replaced.
fn planted(away: &Away, sealed: &str) -> String {
    format!("{}={sealed}", away.jar.rsplit_once('=').unwrap().0)
}

/// What was on the page is what the client gets: each of it changed on the way, under any seal but ours, gets nothing.
#[tokio::test]
async fn what_was_on_the_page_cannot_be_changed_on_the_way() {
    let world = World::new().await;
    let program = Program::of(&world).await;
    let mut away = program.away(&world).await;
    let sealed = away.jar.rsplit_once('=').unwrap().1.to_owned();
    let asked: Value = codes::ASKED.open(&world.state, &sealed).unwrap();
    let on_the_page = asked["what"]["client"].as_object().unwrap().clone();
    let mallorys = register(&world.app, "Mallory", &["http://127.0.0.1/callback"]).await;
    let changes = [
        ("client_id", json!(mallorys)),
        ("redirect_uri", json!("http://127.0.0.1:50999/callback")),
        ("code_challenge", json!(weft_adapter_crypto::pkce_challenge("mallorys-verifier"))),
        ("state", json!("mallorys-state")),
        ("resource", json!("https://evil.example/v1/mcp")),
        ("access", json!("reads_every")),
    ];
    assert_eq!(on_the_page.len(), changes.len(), "each of them is changed: {on_the_page:?}");
    let theirs = TestSealer::under("another key");
    for (name, value) in changes {
        assert_ne!(on_the_page[name], value, "{name}");
        let mut changed = asked.clone();
        changed["what"]["client"][name] = value.clone();
        let text = changed.to_string();
        let of_another_kind = codes::ANSWERED.seal(&world.state, &changed);
        let under_their_key = base64url::encode(&theirs.seal(&text, "asked-at-github"));
        for cookie in [under_their_key, of_another_kind, base64url::encode(text.as_bytes())] {
            away.jar = planted(&away, &cookie);
            assert_refused(&back(&world, &away).await, StatusCode::BAD_REQUEST, "another browser");
        }
    }
    // One letter of the seal changed, anywhere.
    for at in (0..sealed.len()).step_by(97) {
        let mut changed = sealed.clone();
        changed.replace_range(at..=at, if &sealed[at..=at] == "A" { "B" } else { "A" });
        away.jar = planted(&away, &changed);
        assert_refused(&back(&world, &away).await, StatusCode::BAD_REQUEST, "another browser");
    }
    // As it was sealed, it is granted: nothing but the seal refused the rest. What an address says besides is not read.
    away.jar = planted(&away, &sealed);
    let code = away.named(&world.github, person("octocat"));
    let more = "access=reads_every&redirect_uri=http%3A%2F%2F127.0.0.1%3A50999%2Fcallback&code_challenge=x";
    let answer = away.back(&world.app, &format!("{code}&{more}")).await;
    assert!(handed(&answer), "{} {}", answer.location(), answer.body);
    assert_eq!(program.token(&world, &answer.location()).await.json()["scope"], "team");
}

/// "early": whoever leaves at any moment of the return hands over nothing, and the client is told; as time runs out at
/// any, their browser is.
#[tokio::test]
async fn the_client_is_told_access_denied_when_the_person_left_at_any_moment_of_the_return() {
    let clock = Arc::new(Meanwhile { clock: Some(ManualClock::at(1_000_000)), ..Meanwhile::default() });
    let world = World::at(Arc::clone(&clock)).await;
    let program = Program::of(&world).await;
    let away = program.away(&world).await;
    clock.read.store(0, Ordering::SeqCst);
    assert!(handed(&back(&world, &away).await));
    let readings = clock.read.load(Ordering::SeqCst);
    assert!(readings >= 3, "before the nonce, as it is taken, and after: {readings}");
    for at in 1..=readings {
        for leaves in [true, false] {
            let away = program.away(&world).await;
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
            let answer = back(&world, &away).await;
            assert!(clock.then.lock().unwrap().is_none(), "it happened");
            if leaves {
                let to = answer.location();
                assert!(to.starts_with(&format!("{REDIRECT}?error=access_denied&")), "{to} {}", answer.body);
                assert!(to.ends_with(SAID) && !to.contains("code="), "{to}");
            } else {
                assert_refused(&answer, StatusCode::GONE, "longer than ten minutes");
            }
            world.state.accounts().add_member(&TeamId::first(), "octocat").await.unwrap();
        }
    }
}

/// A browser keeps a cookie of up to 4096 bytes. What is sealed on the way to GitHub, and the answer on the way back, fit
/// for the largest client that is let register, asking for the most it may.
#[tokio::test]
async fn the_largest_client_fits_the_cookies_a_browser_keeps() {
    let mut world = World::new().await;
    world.state.sealer = Arc::new(XChaChaSealer::ephemeral());
    world.app = super::router(world.state.clone());
    let login = "o".repeat(39);
    world.jar = browser(&world.state, &login, true).await;
    // Paths as long as a redirect may be, a name of the widest letters, and a state that JSON writes at twice its length.
    let path = "p".repeat(128 - "http://localhost:65535/0".len());
    let redirects: Vec<String> = (0..4).map(|n| format!("http://localhost:65535/{path}{n}")).collect();
    let redirects: Vec<&str> = redirects.iter().map(String::as_str).collect();
    let longer = json!({"client_name": "x", "redirect_uris": [format!("{}p", redirects[0])]}).to_string();
    let refused = send(&world.app, Method::POST, "/oauth/register", &[], &longer).await;
    assert_eq!(refused.status, StatusCode::BAD_REQUEST, "no redirect is longer");
    let id = register(&world.app, &"\u{1d51a}".repeat(64), &redirects).await;
    let asks = asking(&id, redirects[3], &"%22".repeat(256));
    let challenge = weft_adapter_crypto::pkce_challenge(VERIFIER);
    let asks = asks.replace(&challenge, &"c".repeat(128));

    let fits = |answer: &Answer| {
        let kept = answer.headers[header::SET_COOKIE].to_str().unwrap().to_owned();
        assert!(kept.len() <= 4000, "a cookie of {} bytes, with what it is kept by", kept.len());
        assert!(kept.len() > 2500, "the largest there is: {}", kept.len());
        kept
    };
    let sent = choose(&world.app, &world.jar, &asks, FULL).await;
    fits(&sent);
    let away = Away::to_github(&world.app, &world.jar, &sent).await;
    let code = away.named(&world.github, person(&login));
    let returned = format!("/v1/auth/github/callback?code={code}&state={}", away.state);
    let page = send(&world.app, Method::GET, &returned, &[("cookie", &away.jar)], "").await;
    let kept = fits(&page);
    let answer = send(&world.app, Method::GET, &goes_on_to(&page), &[("cookie", &kept)], "").await;
    let to = answer.location();
    assert!(to.starts_with(&format!("{}?code=", redirects[3])), "{to}");
    assert!(to.ends_with(&format!("&state={}", "%22".repeat(256))), "{to}");
}
