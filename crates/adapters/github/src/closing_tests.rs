//! GitHub lets go of a connection nothing was asked on for a while, and may do so just as the next call arrives:
//! a person who signs in would then be told that GitHub cannot be reached.

use weft_testkit::closing::Closing;

use super::*;

/// What GitHub answers both calls here with: a token, and who it is of.
const BOTH: &str = r#"{"access_token":"the-token","id":7,"login":"ada"}"#;

fn at(github: &Closing) -> GitHubOAuth {
    GitHubOAuth::at("the-client", "the-apps-secret", &github.url, &github.url, &Trust::default())
}

#[test]
fn a_sign_in_asks_on_no_connection_github_may_be_closing() {
    let github = Closing::after(1, BOTH);
    let oauth = at(&github);
    let token = oauth.exchange("a-code", "https://weft.test/back", None).expect("the token");
    let user: User = oauth.get(&token, "/user").expect("who signed in");
    assert_eq!(user.login, "ada");
    assert_eq!(github.arrived(), ["POST /login/oauth/access_token", "GET /user"]);
}

/// A code is good for one exchange: sent again by itself, it would be refused, and hide why the first was lost.
#[test]
fn a_codes_exchange_lost_on_the_way_is_not_sent_again() {
    let github = Closing::after(0, BOTH);
    let lost = at(&github).exchange("a-code", "https://weft.test/back", None);
    assert!(matches!(lost, Err(GitHubError::Unavailable(_))), "{lost:?}");
    assert_eq!(github.arrived(), ["POST /login/oauth/access_token"]);
}
