//! The `GitHubSignIn` contract: `weft_testkit::github_sign_in_contract!(async make(), run)`, where `make`
//! gives `((adapter, code, confirming), guard)`: a code GitHub issued for `Octocat` (id 583231, an admin of the organisation
//! `Acme` and in its team `design`, whose account was made at [`OCTOCAT_MADE`]), usable once; another it
//! issued for them when asked with [`CHALLENGE`]; and whatever must live as long as the test.

use weft_ports::{GitHubError, GitHubSignIn, SentFor};

pub const REDIRECT: &str = "https://cp.weft.test/v1/auth/github/callback";

/// RFC 7636's own example, a verifier and its S256 challenge.
pub const VERIFIER: &str = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";
pub const CHALLENGE: &str = "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM";

/// When Octocat's account was made: 2011-01-25T18:44:36Z, as GitHub writes it.
pub const OCTOCAT_MADE: u64 = 1_295_981_076_000;

/// A query parameter's decoded value (`+` and `%XX`), from a URL.
fn query(url: &str, name: &str) -> Option<String> {
    let query = url.split_once('?')?.1;
    let raw = query.split('&').find_map(|pair| pair.strip_prefix(&format!("{name}=")))?;
    let bytes = raw.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while let Some(&byte) = bytes.get(i) {
        match byte {
            b'+' => out.push(b' '),
            b'%' => {
                out.push(u8::from_str_radix(std::str::from_utf8(&bytes[i + 1..i + 3]).ok()?, 16).ok()?);
                i += 2;
            }
            _ => out.push(byte),
        }
        i += 1;
    }
    String::from_utf8(out).ok()
}

pub async fn sends_people_to_github_with_the_state_and_the_way_back(
    github: &(impl GitHubSignIn, String, String),
) {
    let url = github.0.authorize_url("s t&x=1", REDIRECT, SentFor::SigningIn);
    assert!(url.contains("/login/oauth/authorize?"), "{url}");
    assert_eq!(query(&url, "state").as_deref(), Some("s t&x=1"), "{url}");
    assert_eq!(query(&url, "redirect_uri").as_deref(), Some(REDIRECT), "{url}");
    assert!(query(&url, "scope").is_some_and(|s| s.contains("read:org")), "{url}");
    assert!(query(&url, "client_id").is_some_and(|c| !c.is_empty()), "{url}");
    assert!(query(&url, "prompt").is_none() && query(&url, "code_challenge").is_none(), "{url}");
}

pub async fn has_people_choose_their_account_to_confirm(github: &(impl GitHubSignIn, String, String)) {
    let url = github.0.authorize_url("s t&x=1", REDIRECT, SentFor::Confirming { challenge: CHALLENGE });
    assert_eq!(query(&url, "prompt").as_deref(), Some("select_account"), "{url}");
    assert_eq!(query(&url, "code_challenge").as_deref(), Some(CHALLENGE), "{url}");
    assert_eq!(query(&url, "code_challenge_method").as_deref(), Some("S256"), "{url}");
    assert_eq!(query(&url, "state").as_deref(), Some("s t&x=1"), "{url}");
}

pub async fn takes_a_code_asked_for_with_a_challenge_from_its_verifier(
    github: &(impl GitHubSignIn, String, String),
) {
    let user = github.0.identify(&github.2, REDIRECT, Some(VERIFIER)).await.unwrap();
    assert_eq!(user.id, 583_231);
}

pub async fn refuses_a_code_asked_for_with_another_challenge(github: &(impl GitHubSignIn, String, String)) {
    let others = github.0.identify(&github.2, REDIRECT, Some(CHALLENGE)).await;
    assert!(matches!(others, Err(GitHubError::Refused(_))), "{others:?}");
}

pub async fn refuses_a_code_asked_for_with_a_challenge_and_sent_without(
    github: &(impl GitHubSignIn, String, String),
) {
    let bare = github.0.identify(&github.2, REDIRECT, None).await;
    assert!(matches!(bare, Err(GitHubError::Refused(_))), "{bare:?}");
}

pub async fn identifies_who_signed_in(github: &(impl GitHubSignIn, String, String)) {
    let user = github.0.identify(&github.1, REDIRECT, None).await.unwrap();
    assert_eq!((user.id, user.login.as_str()), (583_231, "octocat"));
    assert_eq!(user.orgs.into_iter().collect::<Vec<_>>(), ["acme"]);
    assert_eq!(user.teams.into_iter().collect::<Vec<_>>(), ["acme/design"]);
    assert_eq!(user.admin_of.into_iter().collect::<Vec<_>>(), ["acme"]);
    assert_eq!(user.created_at, Some(weft_domain::Timestamp::from_millis(OCTOCAT_MADE)));
}

pub async fn takes_a_code_once(github: &(impl GitHubSignIn, String, String)) {
    github.0.identify(&github.1, REDIRECT, None).await.unwrap();
    let again = github.0.identify(&github.1, REDIRECT, None).await;
    assert!(matches!(again, Err(GitHubError::Refused(_))), "{again:?}");
}

pub async fn refuses_a_code_github_never_issued(github: &(impl GitHubSignIn, String, String)) {
    let forged = github.0.identify("not-a-code-github-issued", REDIRECT, None).await;
    assert!(matches!(forged, Err(GitHubError::Refused(_))), "{forged:?}");
}

#[macro_export]
macro_rules! github_sign_in_contract {
    (async $make:expr, $run:path) => {
        mod github_sign_in_contract {
            #[allow(unused_imports)]
            use super::*;
            $crate::__contract_cases!(github_sign_in; async $make, $run;
                sends_people_to_github_with_the_state_and_the_way_back,
                has_people_choose_their_account_to_confirm,
                takes_a_code_asked_for_with_a_challenge_from_its_verifier,
                refuses_a_code_asked_for_with_another_challenge,
                refuses_a_code_asked_for_with_a_challenge_and_sent_without,
                identifies_who_signed_in,
                takes_a_code_once,
                refuses_a_code_github_never_issued);
        }
    };
}
