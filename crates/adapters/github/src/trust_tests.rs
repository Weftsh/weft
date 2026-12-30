//! Whose word the four clients take for GitHub's certificate (decision 2228): Mozilla's authorities', and where those
//! refuse it, those in the file the operator named. Each is tried by what the control plane has it do.

use std::path::PathBuf;

use weft_domain::{RepoRef, RepoToken};
use weft_ports::{ChangesBase, GitHubApp as _, PullRequests as _, RepoChanges as _};
use weft_testkit::own_authority::OwnAuthority;

use super::*;
use crate::app::tests::the_apps_key;

/// What the four ask as they are used below, in order.
const ASKED: [&str; 9] = [
    "POST /login/oauth/access_token",
    "GET /user",
    "GET /user/orgs?per_page=100&page=1",
    "GET /user/teams?per_page=100&page=1",
    "GET /user/memberships/orgs?state=active&per_page=100&page=1",
    "GET /app/installations/7",
    "GET /repos/acme/shop/issues/1/comments?per_page=100&page=1",
    "POST /repos/acme/shop/issues/1/comments",
    "GET /repos/acme/shop/compare/heads%2Fmain...aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa?per_page=1",
];

fn answer(call: &str) -> (u16, &'static str) {
    match call {
        "POST /login/oauth/access_token" => (200, r#"{"access_token":"the-token"}"#),
        "GET /user" => (200, r#"{"id":7,"login":"ada"}"#),
        "GET /app/installations/7" => (200, r#"{"account":{"login":"acme","type":"Organization"}}"#),
        "POST /repos/acme/shop/issues/1/comments" => (201, "{}"),
        compared if compared.contains("/compare/") => (200, r#"{"status":"identical","files":[]}"#),
        _ => (200, "[]"),
    }
}

/// Somebody signed in, the App asked for an installation, a comment made and two commits compared, each at `url` by a client that goes by the
/// authorities in `file`: what each came to.
fn used(url: &str, file: Option<PathBuf>) -> [(&'static str, Result<(), String>); 4] {
    let trust = Trust::new(file);
    let runtime = tokio::runtime::Runtime::new().unwrap();
    runtime.block_on(async {
        let sign_in = GitHubOAuth::at("the-client", "the-apps-secret", url, url, &trust);
        let signed_in = sign_in.identify("a-code", "https://weft.test/back", None).await;
        let app = GitHubAppClient::at("1", "weft", the_apps_key(), url, url, &trust).unwrap();
        let installed = app.account(7).await;
        let token = RepoToken::new("a-token", Timestamp::from_millis(1));
        let comments = GitHubPullRequests::without_token(url, &trust).holding(&token);
        let shop = RepoRef::parse("acme/shop").unwrap();
        let said = comments.upsert_comment(&shop, 1, &weft_testkit::pull_requests::saying("Ready")).await;
        let changes = GitHubRepoChanges::without_token(url, &trust).holding(&token);
        let compared = changes.between(&shop, &ChangesBase::Branch("main".to_owned()), &"a".repeat(40)).await;
        [
            ("sign-in", signed_in.map(drop).map_err(|e| e.to_string())),
            ("the App", installed.map(drop).map_err(|e| e.to_string())),
            ("pull request comments", said.map_err(|e| e.to_string())),
            ("changed files", compared.map(drop).map_err(|e| e.to_string())),
        ]
    })
}

#[test]
fn each_client_gets_its_answer_by_the_authority_the_operator_named() {
    let github = OwnAuthority::start(answer);
    for (client, came_to) in used(&github.url, Some(github.file())) {
        assert_eq!(came_to, Ok(()), "{client}");
    }
    assert_eq!(github.reached(), ASKED);
}

#[test]
fn each_client_is_refused_without_that_authority_and_github_hears_nothing() {
    let (github, another) = (OwnAuthority::start(answer), OwnAuthority::start(answer));
    let missing = another.file().with_file_name("missing.pem");
    for (file, says) in [
        (None, "UnknownIssuer".to_owned()),
        (Some(another.file()), another.file().display().to_string()),
        (Some(missing.clone()), missing.display().to_string()),
    ] {
        for (client, came_to) in used(&github.url, file) {
            let why = came_to.expect_err(client);
            assert!(why.contains("UnknownIssuer") && why.contains(&says), "{client}: {why}");
        }
    }
    assert_eq!(github.reached(), [""; 0]);
}

#[test]
fn a_file_that_cannot_be_read_stops_no_call_that_does_not_need_it() {
    let github = weft_testkit::closing::Closing::after(1, r#"{"account":{"login":"acme","type":"User"}}"#);
    let trust = Trust::new(Some("/nowhere/at/all.pem".into()));
    let app = GitHubAppClient::at("1", "weft", the_apps_key(), &github.url, &github.url, &trust).unwrap();
    let runtime = tokio::runtime::Runtime::new().unwrap();
    runtime.block_on(app.account(7)).expect("an answer that no certificate stands in front of");
}
