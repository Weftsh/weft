//! The `AccountStore` contract: `weft_testkit::account_store_contract!((store, guard))`, or `(async make(), run)`.

use std::collections::BTreeSet;

use weft_domain::{
    AgentGrant, AgentScope, ApiToken, ClientAccess, ClientGrant, GitHubLogin, GitHubUser, Member, ProjectId,
    ProjectSlug, Reach, Readable, SignedIn, TeamId, Timestamp,
};
use weft_ports::AccountStore;

#[path = "account_store_people.rs"]
mod people;
pub use people::*;

pub(crate) fn team(id: &str) -> TeamId {
    TeamId::parse(id).unwrap()
}

pub(crate) fn login(text: &str) -> GitHubLogin {
    GitHubLogin::parse(text).unwrap()
}

pub(crate) fn member(name: &str, at: u64) -> Member {
    Member { login: login(name), github_id: None, added_at: Timestamp::from_millis(at) }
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
        admin_of: BTreeSet::new(),
        // When the account was made is kept: a team of one's own may need it (decision 0088).
        created_at: Some(Timestamp::from_millis(1_295_981_076_000)),
    };
    let signed_in = SignedIn { user, until: Timestamp::from_millis(43_200_000) };
    store.start_session("digest-1", signed_in.clone()).await.unwrap();
    assert_eq!(store.session("digest-1").await.unwrap(), Some(signed_in));
    assert_eq!(store.session("digest-2").await.unwrap(), None);
}

pub async fn ends_one_session_and_keeps_the_others(store: &impl AccountStore) {
    let signed_in = |id, name: &str| SignedIn {
        user: GitHubUser {
            id,
            login: login(name),
            name: None,
            orgs: BTreeSet::new(),
            teams: BTreeSet::new(),
            admin_of: BTreeSet::new(),
            created_at: None,
        },
        until: Timestamp::from_millis(43_200_000),
    };
    store.start_session("digest-1", signed_in(1, "octocat")).await.unwrap();
    store.start_session("digest-2", signed_in(2, "hubot")).await.unwrap();
    store.end_session("digest-1").await.unwrap();
    store.end_session("digest-9").await.unwrap();
    assert_eq!(store.session("digest-1").await.unwrap(), None);
    assert_eq!(store.session("digest-2").await.unwrap(), Some(signed_in(2, "hubot")));
}

/// A session over is forgotten though nobody signed out of it, and one with a moment left is not.
pub async fn forgets_the_sessions_that_are_over_and_no_other(store: &impl AccountStore) {
    let until = |millis| SignedIn {
        user: GitHubUser {
            id: 1,
            login: login("octocat"),
            name: None,
            orgs: BTreeSet::new(),
            teams: BTreeSet::new(),
            admin_of: BTreeSet::new(),
            created_at: None,
        },
        until: Timestamp::from_millis(millis),
    };
    for (digest, end) in [("over", 4_999), ("over-now", 5_000), ("on", 5_001)] {
        store.start_session(digest, until(end)).await.unwrap();
    }
    assert_eq!(store.forget_ended_sessions(Timestamp::from_millis(5_000)).await.unwrap(), 2);
    assert_eq!(store.session("over").await.unwrap(), None);
    assert_eq!(store.session("over-now").await.unwrap(), None);
    assert_eq!(store.session("on").await.unwrap(), Some(until(5_001)));
    assert_eq!(store.forget_ended_sessions(Timestamp::from_millis(5_000)).await.unwrap(), 0);
}

/// octocat's own token, as `weft login` has it kept: `tok_1`, found by `digest-1`.
pub fn personal_token(made: Timestamp, stops: Timestamp) -> ApiToken {
    ApiToken {
        id: "tok_1".to_owned(),
        team: team("team_a"),
        digest: "digest-1".to_owned(),
        login: Some(login("octocat")),
        created_at: made,
        expires_at: stops,
        agent: None,
        client: None,
    }
}

/// A personal token keeps the moment it stops (decision 0066), as an agent's does.
pub async fn finds_a_token_by_its_digest(store: &impl AccountStore) {
    let token = personal_token(Timestamp::from_millis(5), Timestamp::from_millis(7_776_000_005));
    store.add_member(&team("team_a"), member("octocat", 1)).await.unwrap();
    assert!(store.add_token(token.clone()).await.unwrap());
    assert_eq!(store.token("digest-1").await.unwrap(), Some(token));
    assert_eq!(store.token("digest-2").await.unwrap(), None);
}

/// One given to an MCP client keeps the client's name, letter for letter (decision 0161).
pub async fn keeps_the_client_a_token_was_given_to(store: &impl AccountStore) {
    let own = personal_token(Timestamp::from_millis(5), Timestamp::from_millis(7_776_000_005));
    let client = ClientGrant { name: "Claude \"Code\" ✳".to_owned(), access: ClientAccess::Full };
    let given = ApiToken { client: Some(client), ..own };
    store.add_member(&given.team, member("octocat", 1)).await.unwrap();
    assert!(store.add_token(given.clone()).await.unwrap());
    assert_eq!(store.token("digest-1").await.unwrap(), Some(given.clone()));
    assert_eq!(store.tokens(&given.team).await.unwrap(), [given]);
}

/// One that only reads is kept as that, with the projects it was held to: read back as its member's own, it could do all
/// that they can (decision 0241).
pub async fn keeps_what_a_client_that_only_reads_was_let_read(store: &impl AccountStore) {
    let made = personal_token(Timestamp::from_millis(5), Timestamp::from_millis(7_776_000_005));
    store.add_member(&made.team, member("octocat", 1)).await.unwrap();
    let chosen = ["prj_1", "prj_2"].map(|id| ProjectId::parse(id).unwrap());
    let some = Readable::these(chosen.into_iter().collect()).unwrap();
    for (n, reads) in [Readable::Every, some].into_iter().enumerate() {
        let client = ClientGrant { name: "Claude".to_owned(), access: ClientAccess::Read(reads) };
        let (id, digest) = (format!("tok_{n}"), format!("digest-{n}"));
        let given = ApiToken { id, digest: digest.clone(), client: Some(client), ..made.clone() };
        assert!(store.add_token(given.clone()).await.unwrap());
        assert_eq!(store.token(&digest).await.unwrap(), Some(given.clone()));
        assert!(store.tokens(&given.team).await.unwrap().contains(&given));
    }
}

fn agent_token(id: &str, digest: &str, login: Option<GitHubLogin>, reach: Reach) -> ApiToken {
    ApiToken {
        id: id.to_owned(),
        team: team("team_a"),
        digest: digest.to_owned(),
        login,
        created_at: Timestamp::from_millis(5),
        expires_at: Timestamp::from_millis(86_400_005),
        agent: Some(AgentGrant {
            name: "claude".to_owned(),
            scope: AgentScope { project: ProjectSlug::parse("shop").unwrap(), reach },
        }),
        client: None,
    }
}

pub async fn keeps_an_agent_token_with_its_scope_and_last_day(store: &impl AccountStore) {
    let members = agent_token("tok_1", "digest-1", Some(login("octocat")), Reach::Previews);
    let operators = agent_token("tok_2", "digest-2", None, Reach::Production);
    store.add_member(&team("team_a"), member("octocat", 1)).await.unwrap();
    assert!(store.add_token(members.clone()).await.unwrap());
    assert!(store.add_token(operators.clone()).await.unwrap());
    assert_eq!(store.token("digest-1").await.unwrap(), Some(members));
    assert_eq!(store.token("digest-2").await.unwrap(), Some(operators));
}

pub async fn lists_tokens_by_id_and_revokes_one(store: &impl AccountStore) {
    let second = agent_token("tok_2", "digest-2", None, Reach::Previews);
    let first = agent_token("tok_1", "digest-1", Some(login("octocat")), Reach::Previews);
    let theirs = ApiToken { team: team("team_b"), ..agent_token("tok_3", "digest-3", None, Reach::Previews) };
    store.add_member(&team("team_a"), member("octocat", 1)).await.unwrap();
    for token in [&second, &first, &theirs] {
        assert!(store.add_token(token.clone()).await.unwrap());
    }
    assert_eq!(store.tokens(&team("team_a")).await.unwrap(), vec![first, second.clone()]);
    assert!(!store.revoke_token(&team("team_a"), "tok_3").await.unwrap(), "another team's token");
    assert!(store.revoke_token(&team("team_a"), "tok_1").await.unwrap());
    assert!(!store.revoke_token(&team("team_a"), "tok_1").await.unwrap());
    assert_eq!(store.token("digest-1").await.unwrap(), None);
    assert_eq!(store.tokens(&team("team_a")).await.unwrap(), vec![second]);
    assert_eq!(store.tokens(&team("team_b")).await.unwrap(), vec![theirs]);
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
                ends_one_session_and_keeps_the_others,
                forgets_the_sessions_that_are_over_and_no_other,
                finds_a_token_by_its_digest,
                keeps_the_client_a_token_was_given_to,
                keeps_what_a_client_that_only_reads_was_let_read,
                keeps_an_agent_token_with_its_scope_and_last_day,
                lists_tokens_by_id_and_revokes_one,
                removing_a_member_forgets_their_tokens_for_good,
                keeps_no_token_of_someone_who_is_not_on_its_team,
                lists_the_teams_of_a_member_in_the_order_they_joined,
                a_member_is_the_first_account_to_sign_in_under_the_login_that_was_added,
                finds_a_session_with_its_persons_teams_the_first_joined_first,
                a_session_loses_a_team_with_its_place_there_and_all_of_them_as_it_ends,
                a_session_is_on_the_teams_of_its_account_and_of_no_other_that_had_its_login,
                a_session_is_on_a_team_by_its_login_until_an_account_has_signed_in_under_it,
                a_login_added_while_its_account_is_signed_in_is_that_accounts_at_once,
                a_member_who_changed_their_login_is_listed_under_the_new_one_with_their_tokens,
                a_member_listed_twice_is_listed_once_and_nobody_loses_their_place_to_a_new_login,
                founds_one_team_for_one_account_however_often_it_asks,
                founds_a_team_of_another_id_where_the_logins_own_is_somebody_elses,
                founds_a_team_once_and_never_gives_it_back_to_a_founder_who_was_removed,
                keeps_a_teams_last_member_and_all_that_is_theirs,
                of_members_who_remove_each_other_at_once_one_stays,
                a_login_a_policy_names_is_the_first_account_that_comes_under_it);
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
                ends_one_session_and_keeps_the_others,
                forgets_the_sessions_that_are_over_and_no_other,
                finds_a_token_by_its_digest,
                keeps_the_client_a_token_was_given_to,
                keeps_what_a_client_that_only_reads_was_let_read,
                keeps_an_agent_token_with_its_scope_and_last_day,
                lists_tokens_by_id_and_revokes_one,
                removing_a_member_forgets_their_tokens_for_good,
                keeps_no_token_of_someone_who_is_not_on_its_team,
                lists_the_teams_of_a_member_in_the_order_they_joined,
                a_member_is_the_first_account_to_sign_in_under_the_login_that_was_added,
                finds_a_session_with_its_persons_teams_the_first_joined_first,
                a_session_loses_a_team_with_its_place_there_and_all_of_them_as_it_ends,
                a_session_is_on_the_teams_of_its_account_and_of_no_other_that_had_its_login,
                a_session_is_on_a_team_by_its_login_until_an_account_has_signed_in_under_it,
                a_login_added_while_its_account_is_signed_in_is_that_accounts_at_once,
                a_member_who_changed_their_login_is_listed_under_the_new_one_with_their_tokens,
                a_member_listed_twice_is_listed_once_and_nobody_loses_their_place_to_a_new_login,
                founds_one_team_for_one_account_however_often_it_asks,
                founds_a_team_of_another_id_where_the_logins_own_is_somebody_elses,
                founds_a_team_once_and_never_gives_it_back_to_a_founder_who_was_removed,
                keeps_a_teams_last_member_and_all_that_is_theirs,
                of_members_who_remove_each_other_at_once_one_stays,
                a_login_a_policy_names_is_the_first_account_that_comes_under_it);
        }
    };
}
