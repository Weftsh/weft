//! The mark of a browser's sign-in (decision 0259), held to what `specs/tla/KeptAnswers.tla` asks of the control plane:
//! its `SignIn`, `SignOut`, `Answer` and `Refused`. And tried as an attacker would, who has the mark and wants in.

use std::collections::{BTreeMap, BTreeSet};

use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use weft_adapter_crypto::RandomTokens;
use weft_adapter_fakes::FakeGitHub;
use weft_domain::TeamId;
use weft_ports::Tokens;

use super::super::reused_login_tests::{form, signing_in};
use super::super::sign_in_tests::{get, send};
use super::mark_of;
use crate::state::{AppState, InMemory};

const HERE: &str = "https://cp.weft.test";
const SESSION: &str = "__Host-weft_session";
const MARK: &str = "__Host-weft_mark";
const ANN: (u64, &str) = (1, "octocat");
const BOB: (u64, &str) = (2, "hubot");
const CLEARED: &str = "__Host-weft_mark=; Path=/; Max-Age=0; SameSite=Lax; Secure";

/// A browser: it keeps the cookies it is given, and sends them back.
struct Browser<'a> {
    state: &'a AppState<InMemory>,
    jar: BTreeMap<String, String>,
}

impl<'a> Browser<'a> {
    fn new(state: &'a AppState<InMemory>) -> Self {
        Self { state, jar: BTreeMap::new() }
    }

    /// Sends `request` with its cookies, and keeps what the answer sets: the status, where it leads and what it set.
    async fn ask(&mut self, mut request: Request<Body>) -> (StatusCode, String, Vec<String>) {
        let sent: Vec<String> = self.jar.iter().map(|(name, value)| format!("{name}={value}")).collect();
        request.headers_mut().insert(header::COOKIE, sent.join("; ").parse().unwrap());
        let (status, location, set, _) = send(self.state, request).await;
        for cookie in &set {
            let (name, rest) = cookie.split_once('=').unwrap();
            self.jar.insert(name.to_owned(), rest.split(';').next().unwrap().to_owned());
            if cookie.contains("; Max-Age=0") {
                self.jar.remove(name);
            }
        }
        (status, location.unwrap_or_default(), set)
    }

    /// Goes through GitHub as `who`, from the link `start`, whoever is signed in here meanwhile: what it was set.
    async fn signs_in(&mut self, github: &FakeGitHub, who: (u64, &str), start: &str) -> Vec<String> {
        let mut before = Browser::new(self.state);
        let (_, location, _) = before.ask(get(start)).await;
        self.jar.append(&mut before.jar);
        let nonce = location.split("state=").nth(1).unwrap().split('&').next().unwrap();
        let code = github.sign_in_as(who.0, who.1, &[], &[]).unwrap();
        self.ask(get(&format!("/v1/auth/github/callback?code={code}&state={nonce}"))).await.2
    }

    async fn whoami(&mut self) -> (StatusCode, Vec<String>) {
        let (status, _, set) = self.ask(get("/v1/me")).await;
        (status, set)
    }

    async fn signs_out(&mut self, origin: &str) -> StatusCode {
        self.ask(form("/v1/auth/sign-out", "none=1", origin, "")).await.0
    }

    fn has(&self, name: &str) -> Option<&str> {
        self.jar.get(name).map(String::as_str)
    }
}

const START: &str = "/v1/auth/github";

#[tokio::test]
async fn signing_in_sets_a_mark_scripts_can_read_for_as_long_as_the_session() {
    let (state, github) = signing_in(false);
    // The second is a sign-in that was to connect an installation too and could not: signed in all the same.
    for start in [START, "/v1/auth/github?installation=7"] {
        let mut browser = Browser::new(&state);
        let set = browser.signs_in(&github, ANN, start).await;
        let (session, mark) = (browser.has(SESSION).unwrap(), browser.has(MARK).expect(start));
        let session = format!("{SESSION}={session}; Path=/; Max-Age=43200; HttpOnly; SameSite=Lax; Secure");
        let mark = format!("{MARK}={mark}; Path=/; Max-Age=43200; SameSite=Lax; Secure");
        assert!(set.contains(&session) && set.contains(&mark), "{start}: {set:?}");
    }
}

/// `SignIn` and `SignOut`: no mark is used twice, whoever signs in and however the last sign-in ended.
#[tokio::test]
async fn every_sign_in_has_a_mark_of_its_own_and_signing_out_takes_it_away() {
    let (state, github) = signing_in(false);
    let mut browser = Browser::new(&state);
    let mut seen = BTreeSet::new();
    // The same person again, then another, each in place of a session that is still there.
    for who in [ANN, ANN, BOB, ANN] {
        browser.signs_in(&github, who, START).await;
        assert!(seen.insert(browser.has(MARK).unwrap().to_owned()), "{who:?} was given a mark of before");
    }
    assert_eq!(browser.signs_out("https://evil.example").await, StatusCode::FORBIDDEN);
    assert!(
        browser.has(MARK).is_some() && browser.has(SESSION).is_some(),
        "no other site signs a browser out"
    );
    assert_eq!(browser.signs_out(HERE).await, StatusCode::SEE_OTHER);
    assert_eq!((browser.has(MARK), browser.has(SESSION)), (None, None));
    browser.signs_in(&github, ANN, START).await;
    assert!(seen.insert(browser.has(MARK).unwrap().to_owned()), "signed out and in again, with the old mark");
}

/// `Answer`: one may come after its person signed out, and would bring back a mark that is gone
/// (`KeptAnswersMC.must-fail-mended.cfg`).
#[tokio::test]
async fn no_answer_sets_a_mark_whether_it_is_missing_or_wrong() {
    let (state, github) = signing_in(false);
    state.accounts().add_member(&TeamId::first(), ANN.1).await.unwrap();
    // One on the team, and one on none, whose session is there all the same.
    for (who, status) in [(ANN, StatusCode::OK), (BOB, StatusCode::FORBIDDEN)] {
        let mut browser = Browser::new(&state);
        browser.signs_in(&github, who, START).await;
        let right = browser.has(MARK).unwrap().to_owned();
        for mark in [Some(right.as_str()), Some("sha256:another"), None] {
            browser.jar.remove(MARK);
            browser.jar.extend(mark.map(|mark| (MARK.to_owned(), mark.to_owned())));
            assert_eq!(browser.whoami().await, (status, vec![]), "{mark:?}");
            for page in ["/v1/auth/signed-in", START, "/v1/projects"] {
                assert_eq!(browser.ask(get(page)).await.2, Vec::<String>::new(), "{page} with {mark:?}");
            }
            assert_eq!(browser.has(MARK), mark);
        }
    }
}

/// `Refused`: the session ended elsewhere, or this browser has none.
#[tokio::test]
async fn an_answer_that_the_session_is_over_takes_the_mark_away() {
    let (state, github) = signing_in(false);
    let mut browser = Browser::new(&state);
    browser.signs_in(&github, ANN, START).await;
    state.accounts().sign_out(browser.has(SESSION).unwrap()).await.unwrap();
    assert_eq!(browser.whoami().await, (StatusCode::UNAUTHORIZED, vec![CLEARED.to_owned()]));
    assert_eq!(browser.has(MARK), None);
    browser.jar = BTreeMap::from([(MARK.to_owned(), "sha256:left".to_owned())]);
    assert_eq!(browser.whoami().await, (StatusCode::UNAUTHORIZED, vec![CLEARED.to_owned()]));
}

/// The attack: a form on another site, sent to `/v1/me`. It comes without the session (`SameSite=Lax`), and what its
/// answer sets is kept.
#[tokio::test]
async fn another_site_cannot_have_the_mark_of_a_signed_in_browser_cleared() {
    let (state, _) = signing_in(false);
    let sent = form("/v1/me", "none=1", "https://evil.example", "");
    let (status, _, set, _) = send(&state, sent).await;
    assert!(!status.is_success() && set.is_empty(), "{status} {set:?}");
}

#[tokio::test]
async fn an_answer_to_a_bearer_token_sets_no_cookie() {
    let (state, github) = signing_in(false);
    let mut browser = Browser::new(&state);
    browser.signs_in(&github, ANN, START).await;
    let operators = "t".repeat(32);
    for (token, status) in [(operators.as_str(), StatusCode::OK), ("wbt_none", StatusCode::UNAUTHORIZED)] {
        for path in ["/v1/me", "/v1/projects"] {
            let mut request = get(path);
            request.headers_mut().insert(header::AUTHORIZATION, format!("Bearer {token}").parse().unwrap());
            let (answered, _, set) = browser.ask(request).await;
            assert_eq!((answered, set), (status, vec![]), "{path}");
        }
    }
}

/// The attack: a script on the dashboard's page takes the mark away, and tries it as each thing that opens the API.
#[tokio::test]
async fn the_mark_opens_no_operation() {
    let (state, github) = signing_in(false);
    state.accounts().add_member(&TeamId::first(), ANN.1).await.unwrap();
    let mut browser = Browser::new(&state);
    browser.signs_in(&github, ANN, START).await;
    assert_eq!(browser.whoami().await.0, StatusCode::OK, "the session does");
    let mark = browser.has(MARK).unwrap();
    let tried = [
        (header::COOKIE, format!("{MARK}={mark}")),
        (header::COOKIE, format!("{SESSION}={mark}")),
        (header::AUTHORIZATION, format!("Bearer {mark}")),
    ];
    assert!(weft_contracts::OPERATIONS.len() > 50);
    for operation in weft_contracts::OPERATIONS {
        for (name, value) in &tried {
            let request = Request::builder()
                .method(operation.method.as_str())
                .uri(operation.path.replace(['{', '}'], ""))
                .header(header::ORIGIN, HERE)
                .header(name, value)
                .body(Body::empty())
                .unwrap();
            let status = send(&state, request).await.0;
            assert_eq!(status, StatusCode::UNAUTHORIZED, "{} with {name}", operation.id);
        }
    }
}

/// With the digest production has, SHA-256: the mark is that of the session under a label, so having either the session
/// or what the database keeps from it takes turning SHA-256 round.
#[test]
fn the_mark_gives_away_neither_the_session_nor_the_digest_the_database_keeps() {
    let tokens = RandomTokens;
    let session = tokens.issue();
    let (mark, kept) = (mark_of(&tokens, &session), tokens.digest(&session));
    assert_eq!(mark, tokens.digest(&format!("weft_mark of {session}")), "one way, under a label of its own");
    assert_eq!(mark, mark_of(&tokens, &session), "the same for one session");
    assert_ne!(mark, kept);
    let secret = |text: &str| text.trim_start_matches("wbt_").trim_start_matches("sha256:").to_owned();
    assert!(!mark.contains(&secret(&session)) && !mark.contains(&secret(&kept)), "{mark}");
    assert_ne!(tokens.digest(&mark), kept, "nor does it pass for the session where the digest is looked up");
}
