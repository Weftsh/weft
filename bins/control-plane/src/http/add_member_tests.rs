//! Adding a member from the dashboard, held to `specs/tla/AskedAtGitHub.tla` as `weft login` is
//! (`asked_at_github_tests.rs`, which tries what is the same for every kind of request): the model's broken versions, and
//! what is this request's own: whom it adds, what its page says, and what the team hears of it.

use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use axum::http::{Method, StatusCode, header};
use serde_json::{Value, json};
use weft_adapter_fakes::{ManualClock, TestSealer};
use weft_domain::asked_at_github::ASKED_SECONDS;
use weft_domain::{Activity, TeamId, base64url};
use weft_ports::{ActivityStore, Sealer};

use super::asked_at_github::tests::{Away, Meanwhile, World, assert_refused, goes_on_to, person};
use super::codes;
use super::oauth::tests::{Answer, browser, send};
use super::tests::{TOKEN, call};

const ADD: &str = "/v1/auth/members";
const HERE: &str = "http://cp.weft.test";
const BACK_TO_THE_TEAM: &str = "<a href=\"/team/?tab=members\">";

/// The form's button, pressed in octocat's browser with `login` typed.
async fn press(world: &World, login: &str) -> Answer {
    let form = format!("login={}", super::pages::query_value(login));
    send(&world.app, Method::POST, ADD, &[("cookie", &world.jar), ("origin", HERE)], &form).await
}

/// Octocat's browser at GitHub, once they asked to add `login`.
async fn away(world: &World, login: &str) -> Away {
    Away::to_github(&world.app, &world.jar, &press(world, login).await).await
}

async fn back(world: &World, away: &Away) -> Answer {
    away.back(&world.app, &away.named(&world.github, person("octocat"))).await
}

/// Everyone on the team, and everyone asked onto it.
async fn on_the_team(world: &World) -> Vec<String> {
    let (_, list) = call(&world.app, Method::GET, "/v1/members", None, Some(TOKEN)).await;
    let logins = list["members"].as_array().unwrap().iter().map(|m| m["login"].as_str().unwrap().to_owned());
    let mut logins: Vec<String> = logins.collect();
    logins.sort();
    logins
}

async fn written(world: &World) -> Vec<Activity> {
    let mut entries = world.state.activity.recent(&TeamId::first(), 100).await.unwrap();
    entries.retain(|entry| entry.what.starts_with("members.add"));
    entries
}

/// Refused as every request is, with the way back to the team.
fn assert_nobody(answer: &Answer, status: StatusCode, why: &str) {
    assert_refused(answer, status, why);
    assert!(answer.body.contains(BACK_TO_THE_TEAM), "{}", answer.body);
}

/// What the page says in its first paragraph, once somebody was added.
fn said(answer: &Answer) -> &str {
    assert_eq!(answer.status, StatusCode::OK, "{}", answer.body);
    assert!(answer.body.contains(&format!("{BACK_TO_THE_TEAM}Back to your team</a>")), "{}", answer.body);
    answer.body.split_once("<p>").unwrap().1.split_once("</p>").unwrap().0
}

/// "session": asks GitHub nothing. The API says what to run instead, and a token still adds.
#[tokio::test]
async fn a_session_alone_adds_nobody_and_github_naming_the_same_person_does() {
    let world = World::new().await;
    let by_page = [("cookie", world.jar.as_str()), ("origin", HERE), ("content-type", "application/json")];
    let refused = send(&world.app, Method::POST, "/v1/members", &by_page, r#"{"login":"hubot"}"#).await;
    assert_eq!(refused.status, StatusCode::FORBIDDEN, "{}", refused.body);
    assert!(refused.json()["message"].as_str().unwrap().contains("`weft members add`"), "{}", refused.body);

    let page = press(&world, " @Hubot ").await;
    assert_eq!((page.status, page.location()), (StatusCode::OK, String::new()));
    assert_eq!(page.headers[header::CACHE_CONTROL], "no-store");
    assert!(goes_on_to(&page).starts_with("/v1/auth/github/confirm?request="), "{}", page.body);
    assert!(!page.body.contains("github.test"), "a script on a page of ours reads this: {}", page.body);
    let away = Away::to_github(&world.app, &world.jar, &page).await;
    assert_eq!(on_the_team(&world).await, ["monalisa", "octocat"], "nobody yet");

    let answer = back(&world, &away).await;
    let words = "Added hubot: they can sign in with GitHub, use the API and open previews.";
    assert_eq!(said(&answer), words);
    assert_eq!(on_the_team(&world).await, ["hubot", "monalisa", "octocat"]);

    let octocat = weft_testkit::github_account(&weft_domain::GitHubLogin::parse("octocat").unwrap());
    let own = world.state.accounts().issue_token(&TeamId::first(), &octocat).await.unwrap().token;
    for (token, login) in [(own.as_str(), "by-token"), (TOKEN, "by-operator")] {
        let asked = Some(json!({ "login": login }));
        let (status, answer) = call(&world.app, Method::POST, "/v1/members", asked, Some(token)).await;
        assert_eq!((status, &answer["added"]), (StatusCode::CREATED, &json!(true)), "{answer}");
    }
}

/// The log has it as the API writes it, once however often the page is loaded, and the team's servers hear of it: they
/// decide who opens its previews.
#[tokio::test]
async fn the_team_hears_of_it_once_and_the_page_loaded_again_adds_nobody() {
    let world = World::new().await;
    let away = away(&world, "hubot").await;
    let heard = world.state.changes.subscribe_all();
    let code = away.named(&world.github, person("octocat"));
    let returned = format!("/v1/auth/github/callback?code={code}&state={}", away.state);
    let page = send(&world.app, Method::GET, &returned, &[("cookie", &away.jar)], "").await;
    assert!(heard.has_changed().unwrap());
    let kept = page.headers[header::SET_COOKIE].to_str().unwrap();
    for _ in 0..2 {
        let shown = send(&world.app, Method::GET, &goes_on_to(&page), &[("cookie", kept)], "").await;
        assert!(said(&shown).starts_with("Added hubot: "), "{}", shown.body);
        assert_eq!(shown.headers[header::CACHE_CONTROL], "no-store");
    }
    let nobodys = send(&world.app, Method::GET, &goes_on_to(&page), &[("cookie", &world.jar)], "").await;
    assert_nobody(&nobodys, StatusCode::BAD_REQUEST, "another browser");

    let asked = Some(json!({"login": "by-token"}));
    call(&world.app, Method::POST, "/v1/members", asked, Some(TOKEN)).await;
    let entries = written(&world).await;
    let [by_token, by_page] = entries.as_slice() else { panic!("one for each: {entries:?}") };
    assert_eq!((by_page.by.as_str(), by_page.done), ("octocat", true));
    assert_eq!((&by_page.what, &by_page.why), (&by_token.what, &by_token.why), "as the API writes it");
}

/// The words the dashboard and the CLI have for each of the four, with where to say yes.
#[tokio::test]
async fn the_page_says_what_came_of_it() {
    let mut world = World::new().await;
    let add = async |world: &World, login: &str| back(world, &away(world, login).await).await;
    assert_eq!(said(&add(&world, "monalisa").await), "monalisa is a member already.");
    world.state.open_sign_up = true;
    world.app = super::router(world.state.clone());
    let at = format!("{HERE}/v1/auth/join");
    let link = format!("<a href=\"{at}\">{at}</a>");
    let asked = format!("hubot is asked onto your team: they are on it once they say yes at {link}");
    assert_eq!(said(&add(&world, "hubot").await), asked);
    let before = "hubot has been asked, and has not said yes yet, onto your team";
    let before = format!("{before}: they are on it once they say yes at {link}");
    assert_eq!(said(&add(&world, "hubot").await), before);
    assert_eq!(said(&add(&world, "monalisa").await), "monalisa is a member already.");
}

/// "anyone", "looking" and time.
#[tokio::test]
async fn somebody_else_a_second_return_and_a_late_one_add_nobody() {
    let clock = Arc::new(ManualClock::at(1_000_000));
    let world = World::at(Arc::clone(&clock)).await;
    let first = away(&world, "hubot").await;
    let (octocats, _) = person("octocat");
    for (id, login) in [person("monalisa"), (octocats + 1, "octocat")] {
        let answer = first.back(&world.app, &first.named(&world.github, (id, login))).await;
        let why = format!("octocat asked, and GitHub says that you are {login}.");
        assert_nobody(&answer, StatusCode::FORBIDDEN, &why);
    }
    assert_eq!(on_the_team(&world).await, ["monalisa", "octocat"]);
    // Two at the same moment, each with an answer of GitHub's own: one adds.
    let (a, b) = tokio::join!(back(&world, &first), back(&world, &first));
    let (added, refused): (Vec<_>, Vec<_>) = [a, b].into_iter().partition(|a| a.status == StatusCode::OK);
    assert_eq!(added.len(), 1);
    assert_nobody(&refused[0], StatusCode::CONFLICT, "used already");
    assert_nobody(&back(&world, &first).await, StatusCode::CONFLICT, "used already");
    assert_eq!(written(&world).await.len(), 1);

    let late = away(&world, "too-late").await;
    clock.advance(Duration::from_secs(ASKED_SECONDS));
    assert_nobody(&back(&world, &late).await, StatusCode::GONE, "longer than ten minutes");
    // A browser lets go of what it kept at the same moment.
    let code = late.named(&world.github, person("octocat"));
    let returned = format!("/v1/auth/github/callback?code={code}&state={}", late.state);
    let forgotten = send(&world.app, Method::GET, &returned, &[("cookie", &world.jar)], "").await;
    assert_nobody(&forgotten, StatusCode::BAD_REQUEST, "took longer than ten minutes");
    assert_eq!(on_the_team(&world).await, ["hubot", "monalisa", "octocat"]);
}

/// "who": GitHub's yes to `weft login`, or to adding somebody else, is none to this; nor is what was sealed for anything
/// else, or another login put in its place.
#[tokio::test]
async fn whom_it_adds_cannot_be_changed_on_the_way() {
    let world = World::new().await;
    let mut asked = away(&world, "hubot").await;
    let form = "port=50124&state=abcdef0123456789abcd";
    let from_here = [("cookie", world.jar.as_str()), ("origin", HERE)];
    let sent = send(&world.app, Method::POST, "/v1/auth/cli", &from_here, form).await;
    let cli = Away::to_github(&world.app, &world.jar, &sent).await;
    let other = away(&world, "mallory").await;
    for others in [&cli, &other] {
        let yes = others.named(&world.github, person("octocat"));
        let answer = asked.back(&world.app, &yes).await;
        assert_nobody(&answer, StatusCode::BAD_REQUEST, "GitHub did not confirm it");
    }

    let (name, sealed) = asked.jar.rsplit_once('=').map(|(n, s)| (n.to_owned(), s.to_owned())).unwrap();
    let opened: Value = codes::ASKED.open(&world.state, &sealed).unwrap();
    assert_eq!(opened["what"], json!({"member": {"login": "hubot"}}), "whom it adds, and nothing besides");
    let mut changed = opened.clone();
    changed["what"]["member"]["login"] = json!("mallory");
    let theirs = TestSealer::under("another key").seal(&changed.to_string(), "asked-at-github");
    let of_another_kind = [codes::CLI, codes::MCP, codes::CONFIRMS, codes::ANSWERED];
    let mut planted: Vec<String> =
        of_another_kind.iter().map(|kind| kind.seal(&world.state, &opened)).collect();
    planted.push(base64url::encode(&theirs));
    planted.push(base64url::encode(changed.to_string().as_bytes()));
    for cookie in planted {
        asked.jar = format!("{name}={cookie}");
        assert_nobody(&back(&world, &asked).await, StatusCode::BAD_REQUEST, "another browser");
    }
    assert_eq!(on_the_team(&world).await, ["monalisa", "octocat"]);
    // What an address says besides is not read.
    asked.jar = format!("{name}={sealed}");
    let code = asked.named(&world.github, person("octocat"));
    let answer = asked.back(&world.app, &format!("{code}&login=mallory")).await;
    assert!(said(&answer).starts_with("Added hubot: "), "{}", answer.body);
    assert_eq!(on_the_team(&world).await, ["hubot", "monalisa", "octocat"]);
}

/// "early": whoever leaves at any moment of the return adds nobody, nor does a return time runs out on.
#[tokio::test]
async fn nobody_is_added_once_the_person_left_or_time_ran_out_at_any_moment_of_the_return() {
    let clock = Arc::new(Meanwhile { clock: Some(ManualClock::at(1_000_000)), ..Meanwhile::default() });
    let world = World::at(Arc::clone(&clock)).await;
    // Up to the last look at the team and the time, after which it is added: the readings there are from then on are
    // the moment it was added at and those of the log.
    let mut refused = 0;
    for leaves in [true, false] {
        for at in 1.. {
            let login = format!("hubot-{leaves}-{at}");
            let away = away(&world, &login).await;
            let state = world.state.clone();
            let happens = move |clock: &ManualClock| {
                if leaves {
                    let off = async { state.accounts().remove_member(&TeamId::first(), "octocat").await };
                    weft_testkit::block_on(off).unwrap();
                } else {
                    clock.advance(Duration::from_secs(ASKED_SECONDS));
                }
            };
            let code = away.named(&world.github, person("octocat"));
            clock.read.store(0, Ordering::SeqCst);
            *clock.then.lock().unwrap() = Some((at, Box::new(happens)));
            let answer = away.back(&world.app, &code).await;
            assert!(clock.then.lock().unwrap().is_none(), "it happened");
            world.state.accounts().add_member(&TeamId::first(), "octocat").await.unwrap();
            let added = on_the_team(&world).await.contains(&login);
            if answer.status == StatusCode::OK {
                assert!(added);
                break;
            }
            assert!(!added, "{login}");
            refused += 1;
            if leaves {
                assert_nobody(&answer, StatusCode::FORBIDDEN, "no longer on the team");
            } else {
                assert_nobody(&answer, StatusCode::GONE, "longer than ten minutes");
            }
        }
    }
    assert!(refused >= 6, "before the nonce, as it is taken, and after, of each: {refused}");
}

/// A crash after the nonce was taken loses that request, and the same asked again is granted.
#[tokio::test]
async fn what_a_crash_cut_off_can_be_asked_again() {
    let world = World::new().await;
    let lost = away(&world, "hubot").await;
    let nonce = lost.state.split('.').nth(1).unwrap();
    assert!(codes::ASKED.use_up(&world.state, nonce).await.unwrap());
    assert_nobody(&back(&world, &lost).await, StatusCode::CONFLICT, "used already");
    let again = away(&world, "hubot").await;
    assert!(said(&back(&world, &again).await).starts_with("Added hubot: "));
}

/// Before the browser leaves for GitHub.
#[tokio::test]
async fn only_a_member_starts_it_from_a_page_of_ours_for_a_login_that_can_exist() {
    let world = World::new().await;
    let stays = |answer: &Answer, status: StatusCode, why: &str| {
        assert_eq!(answer.status, status, "{}", answer.body);
        assert!(answer.body.contains(why), "{}", answer.body);
        assert_eq!((goes_on_to(answer), answer.location()), Default::default());
        assert!(!answer.headers.contains_key(header::SET_COOKIE));
    };
    for login in ["", "two words", "-hubot", "hu--bot", "<b>", "a`<b>`c", &"h".repeat(40)] {
        let answer = press(&world, login).await;
        stays(&answer, StatusCode::BAD_REQUEST, "is not a GitHub login");
        assert!(answer.body.contains(BACK_TO_THE_TEAM) && !answer.body.contains("<b>"), "{}", answer.body);
    }
    let form = "login=hubot";
    for origin in [Some("https://evil.example"), Some("null"), None] {
        let mut headers = vec![("cookie", world.jar.as_str()), ("accept", "text/html")];
        headers.extend(origin.map(|origin| ("origin", origin)));
        let answer = send(&world.app, Method::POST, ADD, &headers, form).await;
        stays(&answer, StatusCode::FORBIDDEN, "must come from this control plane");
    }
    let nobodys = send(&world.app, Method::POST, ADD, &[("origin", HERE)], form).await;
    stays(&nobodys, StatusCode::UNAUTHORIZED, "Sign in with GitHub");
    let on_no_team = browser(&world.state, "stranger", false).await;
    let from_here = [("cookie", on_no_team.as_str()), ("origin", HERE)];
    let strangers = send(&world.app, Method::POST, ADD, &from_here, form).await;
    stays(&strangers, StatusCode::FORBIDDEN, "stranger is not on a team");
    assert_eq!(on_the_team(&world).await, ["monalisa", "octocat"]);
}
