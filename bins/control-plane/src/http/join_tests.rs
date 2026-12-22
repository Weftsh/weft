//! Being asked onto a team, as the browsers and the CLI of those who sign in meet it (decision
//! 0219).

use std::sync::Arc;

use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use serde_json::{Value, json};
use weft_adapter_fakes::{FakeGitHub, ManualClock};
use weft_domain::{GitHubAccount, GitHubLogin, TeamId};
use weft_ports::ActivityStore;

use super::super::reused_login_tests::{api, form, signing_in, signs_in, with_cookie};
use super::super::sign_in_tests::{get, send};
use crate::state::{AppState, InMemory};

const HERE: &str = "https://cp.weft.test";
const BOB: (u64, &str) = (8, "bob");

fn hers() -> TeamId {
    TeamId::parse("team_gh_alice").unwrap()
}

fn bob() -> GitHubAccount {
    GitHubAccount::new(BOB.0, GitHubLogin::parse(BOB.1).unwrap())
}

/// What the dashboard of `cookie`'s browser is answered when it adds `login` to the team.
async fn adds(state: &AppState<InMemory>, cookie: &str, login: &str) -> (StatusCode, Value) {
    let request = Request::builder()
        .method("POST")
        .uri("/v1/members")
        .header(header::COOKIE, cookie)
        .header(header::ORIGIN, HERE)
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(json!({ "login": login }).to_string()))
        .unwrap();
    let (status, _, _, body) = send(state, request).await;
    (status, serde_json::from_str(&body).unwrap())
}

/// Open to sign-up, with alice on a team of her own that has asked bob onto it: her browser's session too.
async fn alice_asked_bob() -> (AppState<InMemory>, Arc<FakeGitHub>, String) {
    let (state, github) = signing_in(true);
    let (alice, _) = signs_in(&state, &github, (7, "alice")).await;
    let (status, added) = adds(&state, &alice, "bob").await;
    assert_eq!(status, StatusCode::CREATED);
    let at = format!("{HERE}/v1/auth/join");
    assert_eq!(added, json!({"login": "bob", "added": true, "join_at": at}), "and where bob says yes");
    (state, github, alice)
}

/// The team `cookie`'s browser acts for, as `auth.whoami` says it.
async fn team_of(state: &AppState<InMemory>, cookie: &str) -> Option<String> {
    let (_, me) = api(state, cookie, "/v1/me").await;
    serde_json::from_str::<Value>(&me).unwrap()["team"].as_str().map(str::to_owned)
}

#[tokio::test]
async fn someone_asked_onto_a_team_acts_for_none_until_they_press_its_button() {
    let (state, github, alice) = alice_asked_bob().await;
    let (_, members) = api(&state, &alice, "/v1/members").await;
    let members: Value = serde_json::from_str(&members).unwrap();
    assert_eq!(members["members"][1]["login"], "bob", "{members}");
    assert_eq!(members["members"][1]["invited_by"], "alice", "listed as asked: {members}");
    let (browser, landed) = signs_in(&state, &github, BOB).await;
    assert_eq!(landed, "/v1/auth/join?next=%2F", "asked before anything else");
    let (status, why) = api(&state, &browser, "/v1/projects").await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert!(why.contains("alice asked bob onto their team") && why.contains("/v1/auth/join"), "{why}");
    let (status, page) = api(&state, &browser, &landed).await;
    assert_eq!(status, StatusCode::OK);
    for said in ["<strong>alice</strong> asked you", "Join alice's team", "Start a team of my own"] {
        assert!(page.contains(said), "{said}: {page}");
    }
    let yes = form("/v1/auth/join", &browser, HERE, "team=team_gh_alice&next=%2Fservers");
    let (status, location, _, _) = send(&state, yes).await;
    assert_eq!((status, location.as_deref()), (StatusCode::SEE_OTHER, Some("/servers")));
    assert_eq!(team_of(&state, &browser).await.as_deref(), Some("team_gh_alice"));
    let activity = state.activity.recent(&hers(), 5).await.unwrap();
    assert_eq!((activity[0].by.as_str(), activity[0].what.as_str()), ("bob", "joined the team"));
    let (status, _, _, body) =
        send(&state, form("/v1/auth/join", &browser, HERE, "team=team_gh_alice")).await;
    assert_eq!(status, StatusCode::GONE, "it was answered: {body}");
}

#[tokio::test]
async fn someone_asked_starts_a_team_of_their_own_and_joins_the_other_later() {
    let (mut state, github, _) = alice_asked_bob().await;
    let clock = Arc::new(ManualClock::at(1_000_000));
    state.clock = clock.clone();
    let (browser, _) = signs_in(&state, &github, BOB).await;
    let (status, _, _, _) = send(&state, form("/v1/auth/join", &browser, HERE, "own=yes")).await;
    assert_eq!(status, StatusCode::SEE_OTHER);
    assert_eq!(team_of(&state, &browser).await.as_deref(), Some("team_gh_bob"));
    let own = TeamId::parse("team_gh_bob").unwrap();
    let told = state.activity.recent(&own, 5).await.unwrap().len();
    let (status, _, _, _) = send(&state, form("/v1/auth/join", &browser, HERE, "own=yes")).await;
    assert_eq!(status, StatusCode::SEE_OTHER, "a second click goes on as the first did");
    assert_eq!(state.activity.recent(&own, 5).await.unwrap().len(), told, "and nobody joined again");
    let (_, landed) = signs_in(&state, &github, BOB).await;
    assert_eq!(landed, "/", "on a team, they are not asked again as they sign in");
    let (_, page) = api(&state, &browser, "/v1/auth/join").await;
    assert!(page.contains("Join alice's team") && !page.contains("Start a team"), "{page}");
    clock.advance(std::time::Duration::from_secs(60));
    send(&state, form("/v1/auth/join", &browser, HERE, "team=team_gh_alice")).await;
    assert!(state.accounts().is_member(&hers(), &bob()).await.unwrap());
    assert_eq!(team_of(&state, &browser).await.as_deref(), Some("team_gh_bob"), "acting for their own still");
}

/// The attacks: a team nobody asked them onto, and a page of another site that answers for them.
#[tokio::test]
async fn nobody_joins_a_team_that_did_not_ask_them_nor_by_another_sites_form() {
    let (state, github, alice) = alice_asked_bob().await;
    let (carol, _) = signs_in(&state, &github, (9, "carol")).await;
    let (status, _, _, _) = send(&state, form("/v1/auth/join", &carol, HERE, "team=team_gh_alice")).await;
    assert_eq!(status, StatusCode::GONE);
    let (browser, _) = signs_in(&state, &github, BOB).await;
    let elsewhere = form("/v1/auth/join", &browser, "https://shop.weft.test", "team=team_gh_alice");
    assert_eq!(send(&state, elsewhere).await.0, StatusCode::FORBIDDEN);
    assert_eq!(state.accounts().members(&hers()).await.unwrap().len(), 1, "alice alone");
    // Asked twice is asked once, and says so.
    let (status, again) = adds(&state, &alice, "bob").await;
    assert_eq!((status, &again["added"]), (StatusCode::OK, &json!(false)));
    assert!(again["join_at"].is_string(), "not a member already: {again}");
}

/// What sends someone to sign in with somewhere to go brings them back there once they have said.
#[tokio::test]
async fn weft_login_asks_which_team_first_and_then_goes_on() {
    let (state, github, _) = alice_asked_bob().await;
    let (browser, _) = signs_in(&state, &github, BOB).await;
    let cli = "/v1/auth/cli?port=50123&state=abcdef0123456789abcd";
    let (_, location, _, _) = send(&state, with_cookie(get(cli), &browser)).await;
    let location = location.unwrap();
    assert_eq!(location, super::before(cli));
    let (_, page) = api(&state, &browser, &location).await;
    let next = "name=\"next\" value=\"/v1/auth/cli?port=50123&amp;state=abcdef0123456789abcd\"";
    assert_eq!(page.matches(next).count(), 2, "both buttons go on to it: {page}");
    // An old page's form, sent before they said: the CLI is told where to say, and gets no token.
    let fields = "port=50123&state=abcdef0123456789abcd";
    let (_, location, _, _) = send(&state, form("/v1/auth/cli", &browser, HERE, fields)).await;
    let location = location.unwrap();
    assert!(location.contains("error=not_a_member&why=alice%20asked%20bob"), "{location}");
    assert!(!location.contains("token="), "{location}");
}

#[tokio::test]
async fn a_member_adds_someone_at_once_where_sign_up_is_closed() {
    let (state, github) = signing_in(false);
    state.accounts().add_member(&TeamId::first(), "alice").await.unwrap();
    let (alice, _) = signs_in(&state, &github, (7, "alice")).await;
    let (status, added) = adds(&state, &alice, "bob").await;
    assert_eq!((status, added), (StatusCode::CREATED, json!({"login": "bob", "added": true})));
    let (browser, landed) = signs_in(&state, &github, BOB).await;
    assert_eq!(landed, "/");
    assert_eq!(team_of(&state, &browser).await.as_deref(), Some("team_default"));
}
