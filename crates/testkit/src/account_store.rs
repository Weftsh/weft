//! The `AccountStore` contract: `weft_testkit::account_store_contract!((store, guard))`, or `(async make(), run)`.

use std::collections::BTreeSet;

use weft_domain::{ApiToken, GitHubLogin, GitHubUser, Member, SignedIn, TeamId, Timestamp};
use weft_ports::AccountStore;

fn team(id: &str) -> TeamId {
    TeamId::parse(id).unwrap()
}

fn login(text: &str) -> GitHubLogin {
    GitHubLogin::parse(text).unwrap()
}

fn member(name: &str, at: u64) -> Member {
    Member { login: login(name), added_at: Timestamp::from_millis(at) }
}

pub async fn keeps_members_by_team_and_lists_them_by_login(store: &impl AccountStore) {
    assert!(store.add_member(&team("team_a"), member("octocat", 1)).await.unwrap());
    assert!(store.add_member(&team("team_a"), member("hubot", 2)).await.unwrap());
    assert!(store.add_member(&team("team_b"), member("monalisa", 3)).await.unwrap());
    let logins: Vec<String> =
        store.members(&team("team_a")).await.unwrap().into_iter().map(|m| m.login.to_string()).collect();
    assert_eq!(logins, ["hubot", "octocat"]);
}

pub async fn keeps_the_first_addition_of_a_member(store: &impl AccountStore) {
    assert!(store.add_member(&team("team_a"), member("octocat", 1)).await.unwrap());
    assert!(!store.add_member(&team("team_a"), member("octocat", 9)).await.unwrap());
    assert_eq!(store.members(&team("team_a")).await.unwrap(), [member("octocat", 1)]);
}

pub async fn removes_a_member_from_one_team_only(store: &impl AccountStore) {
    store.add_member(&team("team_a"), member("octocat", 1)).await.unwrap();
    store.add_member(&team("team_b"), member("octocat", 1)).await.unwrap();
    assert!(store.remove_member(&team("team_a"), &login("octocat")).await.unwrap());
    assert!(!store.remove_member(&team("team_a"), &login("octocat")).await.unwrap());
    assert!(store.members(&team("team_a")).await.unwrap().is_empty());
    assert_eq!(store.members(&team("team_b")).await.unwrap().len(), 1);
}

pub async fn finds_a_session_by_its_digest(store: &impl AccountStore) {
    let user = GitHubUser {
        id: 583_231,
        login: login("octocat"),
        name: Some("The Octocat".to_owned()),
        orgs: BTreeSet::from(["acme".to_owned()]),
        teams: BTreeSet::from(["acme/design".to_owned(), "acme/web".to_owned()]),
    };
    let signed_in = SignedIn { user, until: Timestamp::from_millis(43_200_000) };
    store.start_session("digest-1", signed_in.clone()).await.unwrap();
    assert_eq!(store.session("digest-1").await.unwrap(), Some(signed_in));
    assert_eq!(store.session("digest-2").await.unwrap(), None);
}

pub async fn finds_a_token_by_its_digest(store: &impl AccountStore) {
    let token = ApiToken {
        id: "tok_1".to_owned(),
        digest: "digest-1".to_owned(),
        login: login("octocat"),
        created_at: Timestamp::from_millis(5),
    };
    store.add_token(token.clone()).await.unwrap();
    assert_eq!(store.token("digest-1").await.unwrap(), Some(token));
    assert_eq!(store.token("digest-2").await.unwrap(), None);
}

#[macro_export]
macro_rules! account_store_contract {
    (async $make:expr, $run:path) => {
        mod account_store_contract {
            #[allow(unused_imports)]
            use super::*;
            $crate::__contract_cases!(account_store; async $make, $run;
                keeps_members_by_team_and_lists_them_by_login,
                keeps_the_first_addition_of_a_member,
                removes_a_member_from_one_team_only,
                finds_a_session_by_its_digest,
                finds_a_token_by_its_digest);
        }
    };
    ($make:expr) => {
        mod account_store_contract {
            #[allow(unused_imports)]
            use super::*;
            $crate::__contract_cases!(account_store; sync $make;
                keeps_members_by_team_and_lists_them_by_login,
                keeps_the_first_addition_of_a_member,
                removes_a_member_from_one_team_only,
                finds_a_session_by_its_digest,
                finds_a_token_by_its_digest);
        }
    };
}
