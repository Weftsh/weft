//! The `AccountStore` contract's cases on who a person is: their GitHub account's number, and never a login alone, which
//! GitHub gives to somebody else once it is given up (decision 0219).

use std::collections::BTreeSet;

use weft_domain::{
    ApiToken, GitHubAccount, GitHubLogin, GitHubUser, Membership, ProjectId, SignedIn, TeamId, Timestamp,
};
use weft_ports::{AccountStore, Removal};

use super::{login, member, team};

/// A GitHub account for a test that signs someone in: each login's own number, the same every time.
pub fn github_account(login: &GitHubLogin) -> GitHubAccount {
    let id =
        login.as_str().bytes().fold(7, |id: u64, byte| id.wrapping_mul(31).wrapping_add(u64::from(byte)));
    // GitHub's numbers, and Postgres's, are signed.
    GitHubAccount::new(id >> 1, login.clone())
}

pub(crate) fn account(id: u64, name: &str) -> GitHubAccount {
    GitHubAccount::new(id, login(name))
}

/// Signs `account` in with a session that ends at `until`.
pub(crate) async fn signs_in(store: &impl AccountStore, account: &GitHubAccount, until: u64) {
    let user = GitHubUser {
        id: account.id(),
        login: account.login().clone(),
        name: None,
        orgs: BTreeSet::new(),
        teams: BTreeSet::new(),
        admin_of: BTreeSet::new(),
        created_at: None,
    };
    let signed_in = SignedIn { user, until: Timestamp::from_millis(until) };
    store.start_session(&digest_of(account, until), signed_in).await.unwrap();
}

/// What `signs_in` keeps the session under.
fn digest_of(account: &GitHubAccount, until: u64) -> String {
    format!("digest-{}-{}-{until}", account.id(), account.login())
}

pub(crate) async fn teams(store: &impl AccountStore, account: &GitHubAccount) -> Vec<TeamId> {
    store.memberships(account).await.unwrap().into_iter().map(|on| on.team).collect()
}

/// A team's members: each login, and whose it is where the team knows.
async fn listed(store: &impl AccountStore, of: &str) -> Vec<(String, Option<u64>)> {
    store.members(&team(of)).await.unwrap().into_iter().map(|m| (m.login.to_string(), m.github_id)).collect()
}

fn personal_token(of: &str, name: &str, digest: &str) -> ApiToken {
    ApiToken {
        id: format!("tok_{digest}"),
        team: team(of),
        digest: digest.to_owned(),
        login: Some(login(name)),
        created_at: Timestamp::from_millis(5),
        expires_at: Timestamp::from_millis(7_776_000_005),
        agent: None,
        client: None,
    }
}

async fn add_token(store: &impl AccountStore, of: &str, name: &str, digest: &str) {
    assert!(store.add_token(personal_token(of, name, digest)).await.unwrap());
}

async fn token_of(store: &impl AccountStore, digest: &str) -> Option<String> {
    store.token(digest).await.unwrap().and_then(|t| t.login).map(|l| l.to_string())
}

/// The attack: someone removed is added again a year later, and a token they, or whoever took it from them, still has
/// works again.
pub async fn removing_a_member_forgets_their_tokens_for_good(store: &impl AccountStore) {
    for of in ["team_a", "team_b"] {
        store.add_member(&team(of), member("octocat", 1)).await.unwrap();
        add_token(store, of, "octocat", &format!("{of}-octocat")).await;
    }
    store.add_member(&team("team_a"), member("hubot", 1)).await.unwrap();
    add_token(store, "team_a", "hubot", "team_a-hubot").await;
    assert!(store.remove_member(&team("team_a"), &login("octocat")).await.unwrap());
    assert!(store.add_member(&team("team_a"), member("octocat", 2)).await.unwrap());
    assert_eq!(token_of(store, "team_a-octocat").await, None);
    assert_eq!(token_of(store, "team_a-hubot").await.as_deref(), Some("hubot"), "another member's stays");
    assert_eq!(
        token_of(store, "team_b-octocat").await.as_deref(),
        Some("octocat"),
        "and theirs for another team"
    );
}

pub async fn keeps_no_token_of_someone_who_is_not_on_its_team(store: &impl AccountStore) {
    store.add_member(&team("team_b"), member("octocat", 1)).await.unwrap();
    let token = personal_token("team_a", "octocat", "digest-1");
    assert!(!store.add_token(token).await.unwrap());
    assert_eq!(token_of(store, "digest-1").await, None);
}

pub async fn lists_the_teams_of_a_member_in_the_order_they_joined(store: &impl AccountStore) {
    store.add_member(&team("team_b"), member("octocat", 1)).await.unwrap();
    store.add_member(&team("team_a"), member("octocat", 2)).await.unwrap();
    store.add_member(&team("team_c"), member("hubot", 3)).await.unwrap();
    let octocat = account(1, "octocat");
    assert_eq!(teams(store, &octocat).await, [team("team_b"), team("team_a")]);
    assert_eq!(teams(store, &account(2, "monalisa")).await, []);
    signs_in(store, &octocat, 100).await;
    assert_eq!(teams(store, &octocat).await, [team("team_b"), team("team_a")], "and once they signed in");
}

/// The attack: GitHub frees a login when its account is renamed or deleted, and anyone may take it.
pub async fn a_member_is_the_first_account_to_sign_in_under_the_login_that_was_added(
    store: &impl AccountStore,
) {
    store.add_member(&team("team_a"), member("alice", 1)).await.unwrap();
    assert_eq!(listed(store, "team_a").await, [("alice".to_owned(), None)], "nobody has come yet");
    let (alice, taker) = (account(7, "alice"), account(9, "alice"));
    signs_in(store, &alice, 100).await;
    signs_in(store, &taker, 200).await;
    assert_eq!(listed(store, "team_a").await, [("alice".to_owned(), Some(7))]);
    assert_eq!(teams(store, &alice).await, [team("team_a")]);
    assert_eq!(teams(store, &taker).await, [], "the login is theirs now, and the place is not");
}

/// What the sign-in check reads at once is what the two reads it stands for say.
async fn session_on(store: &impl AccountStore, account: &GitHubAccount, until: u64) -> Vec<(String, String)> {
    let digest = digest_of(account, until);
    let (session, on) = store.session_with_teams(&digest).await.unwrap().unwrap();
    assert_eq!(Some(&session), store.session(&digest).await.unwrap().as_ref());
    assert_eq!(session.user.account(), *account, "the session's own person");
    assert_eq!(on, store.memberships(account).await.unwrap());
    on.into_iter().map(|on| (on.team.to_string(), on.login.to_string())).collect()
}

fn places<const N: usize>(on: [(&str, &str); N]) -> Vec<(String, String)> {
    on.map(|(team, login)| (team.to_owned(), login.to_owned())).into()
}

pub async fn finds_a_session_with_its_persons_teams_the_first_joined_first(store: &impl AccountStore) {
    for (of, name, at) in [("team_b", "octocat", 1), ("team_c", "octocat", 2), ("team_a", "octocat", 2)] {
        store.add_member(&team(of), member(name, at)).await.unwrap();
    }
    store.add_member(&team("team_a"), member("hubot", 1)).await.unwrap();
    let on = [
        (
            account(1, "octocat"),
            places([("team_b", "octocat"), ("team_a", "octocat"), ("team_c", "octocat")]),
        ),
        (account(2, "hubot"), places([("team_a", "hubot")])),
        (account(3, "monalisa"), places([])),
    ];
    for (who, _) in &on {
        signs_in(store, who, 100).await;
    }
    for (who, places) in &on {
        assert_eq!(session_on(store, who, 100).await, *places);
    }
    assert_eq!(store.session_with_teams("digest-nobodys").await.unwrap(), None);
}

pub async fn a_session_loses_a_team_with_its_place_there_and_all_of_them_as_it_ends(
    store: &impl AccountStore,
) {
    let octocat = account(1, "octocat");
    for of in ["team_a", "team_b"] {
        store.add_member(&team(of), member("octocat", 1)).await.unwrap();
    }
    signs_in(store, &octocat, 100).await;
    store.remove_member(&team("team_a"), octocat.login()).await.unwrap();
    assert_eq!(session_on(store, &octocat, 100).await, places([("team_b", "octocat")]));
    store.end_session(&digest_of(&octocat, 100)).await.unwrap();
    assert_eq!(store.session_with_teams(&digest_of(&octocat, 100)).await.unwrap(), None);
}

/// The attack: whoever took over a member's login signs in, and is taken for the member.
pub async fn a_session_is_on_the_teams_of_its_account_and_of_no_other_that_had_its_login(
    store: &impl AccountStore,
) {
    let (alice, taker, renamed) = (account(7, "alice"), account(9, "alice"), account(7, "alice-dev"));
    store.add_member(&team("team_a"), member("alice", 1)).await.unwrap();
    signs_in(store, &alice, 100).await;
    signs_in(store, &taker, 200).await;
    assert_eq!(session_on(store, &alice, 100).await, places([("team_a", "alice")]), "added by login");
    assert_eq!(session_on(store, &taker, 200).await, [], "the login is theirs now, and the place is not");
    signs_in(store, &renamed, 300).await;
    // Her browser from before the change as well, and still not theirs.
    for (who, until, on) in [(&renamed, 300, 1), (&alice, 100, 1), (&taker, 200, 0)] {
        let hers = places([("team_a", "alice-dev")]);
        assert_eq!(session_on(store, who, until).await, hers[..on], "{who:?}");
    }
}

/// Added once every session under the login was over: it is whoever's has the login, until one of them signs in again.
pub async fn a_session_is_on_a_team_by_its_login_until_an_account_has_signed_in_under_it(
    store: &impl AccountStore,
) {
    let (before, next) = (account(8, "hubot"), account(10, "hubot"));
    signs_in(store, &before, 100).await;
    store.add_member(&team("team_b"), member("hubot", 100)).await.unwrap();
    assert_eq!(session_on(store, &before, 100).await, places([("team_b", "hubot")]));
    signs_in(store, &next, 400).await;
    assert_eq!(session_on(store, &next, 400).await, places([("team_b", "hubot")]));
    assert_eq!(session_on(store, &before, 100).await, [], "the first to sign in since has it");
}

pub async fn a_login_added_while_its_account_is_signed_in_is_that_accounts_at_once(
    store: &impl AccountStore,
) {
    signs_in(store, &account(7, "alice"), 100).await;
    signs_in(store, &account(8, "hubot"), 100).await;
    store.add_member(&team("team_a"), member("alice", 99)).await.unwrap();
    store.add_member(&team("team_a"), member("hubot", 100)).await.unwrap();
    // Hubot's session was over: whoever has the login may be somebody else by now, so their next sign-in says.
    assert_eq!(listed(store, "team_a").await, [("alice".to_owned(), Some(7)), ("hubot".to_owned(), None)]);
}

pub async fn a_member_who_changed_their_login_is_listed_under_the_new_one_with_their_tokens(
    store: &impl AccountStore,
) {
    for of in ["team_a", "team_b"] {
        store.add_member(&team(of), member("alice", 1)).await.unwrap();
        store.add_member(&team(of), member("hubot", 1)).await.unwrap();
        add_token(store, of, "alice", &format!("{of}-alice")).await;
        add_token(store, of, "hubot", &format!("{of}-hubot")).await;
    }
    signs_in(store, &account(7, "alice"), 100).await;
    signs_in(store, &account(7, "alice-dev"), 200).await;
    for of in ["team_a", "team_b"] {
        let members = listed(store, of).await;
        assert_eq!(members, [("alice-dev".to_owned(), Some(7)), ("hubot".to_owned(), None)]);
        assert_eq!(token_of(store, &format!("{of}-alice")).await.as_deref(), Some("alice-dev"));
        assert_eq!(token_of(store, &format!("{of}-hubot")).await.as_deref(), Some("hubot"));
    }
    // A session from before the change is still hers.
    assert_eq!(teams(store, &account(7, "alice")).await, [team("team_a"), team("team_b")]);
}

pub async fn a_member_listed_twice_is_listed_once_and_nobody_loses_their_place_to_a_new_login(
    store: &impl AccountStore,
) {
    let (of, alice) = (team("team_a"), account(7, "alice"));
    store.add_member(&of, member("alice", 1)).await.unwrap();
    signs_in(store, &alice, 100).await;
    // Added again under the login she has just taken: the one place, since when it was hers.
    store.add_member(&of, member("alice-dev", 150)).await.unwrap();
    signs_in(store, &account(7, "alice-dev"), 200).await;
    assert_eq!(listed(store, "team_a").await, [("alice-dev".to_owned(), Some(7))]);
    assert!(!store.add_member(&of, member("alice-dev", 150)).await.unwrap(), "she is on it");
    // Bob gave up `bob`, has not signed in since, and Alice has it now: his place stays his, and hers hers.
    store.add_member(&of, member("bob", 3)).await.unwrap();
    signs_in(store, &account(8, "bob"), 300).await;
    signs_in(store, &account(7, "bob"), 400).await;
    let members = listed(store, "team_a").await;
    assert_eq!(members, [("alice-dev".to_owned(), Some(7)), ("bob".to_owned(), Some(8))]);
    let on = store.memberships(&account(7, "bob")).await.unwrap();
    assert_eq!(on, [Membership { team: of, login: login("alice-dev") }]);
}

pub async fn founds_one_team_for_one_account_however_often_it_asks(store: &impl AccountStore) {
    let alice = account(7, "alice");
    let at = Timestamp::from_millis(5);
    let own = Membership { team: TeamId::own(alice.login()), login: login("alice") };
    let asks = [team("team_1"), team("team_2"), team("team_3")];
    let answers =
        crate::all_at_once(asks.into_iter().map(|fresh| store.found_team(&alice, fresh, at)).collect()).await;
    for on in answers {
        assert_eq!(on.unwrap(), own);
    }
    assert_eq!(teams(store, &alice).await, std::slice::from_ref(&own.team));
    assert_eq!(listed(store, own.team.as_str()).await, [("alice".to_owned(), Some(7))]);
    // On a team already, however they came to it, they found none.
    let bob = account(8, "bob");
    store.add_member(&team("team_a"), member("bob", 1)).await.unwrap();
    let on = store.found_team(&bob, team("team_4"), at).await.unwrap();
    assert_eq!(on, Membership { team: team("team_a"), login: login("bob") });
}

pub async fn founds_a_team_of_another_id_where_the_logins_own_is_somebody_elses(store: &impl AccountStore) {
    let at = Timestamp::from_millis(5);
    let (alice, taker) = (account(7, "alice"), account(9, "alice"));
    let hers = store.found_team(&alice, team("team_1"), at).await.unwrap();
    let theirs = store.found_team(&taker, team("team_2"), at).await.unwrap();
    assert_eq!(theirs.team, team("team_2"), "never the team the login named first");
    assert_eq!(teams(store, &alice).await, std::slice::from_ref(&hers.team));
    assert_eq!(teams(store, &taker).await, [team("team_2")]);
    // Asked at once by two accounts, each gets a team, and one of them the login's own.
    let (bob, other) = (account(11, "bob"), account(12, "bob"));
    let both = vec![store.found_team(&bob, team("team_3"), at), store.found_team(&other, team("team_4"), at)];
    for on in crate::all_at_once(both).await {
        on.unwrap();
    }
    let (bobs, others) = (teams(store, &bob).await, teams(store, &other).await);
    assert!(bobs.len() == 1 && others.len() == 1 && bobs != others, "{bobs:?} {others:?}");
}

/// A co-member removes the founder: the team is the co-member's now, and the founder's next request founds another.
pub async fn founds_a_team_once_and_never_gives_it_back_to_a_founder_who_was_removed(
    store: &impl AccountStore,
) {
    let (alice, at) = (account(7, "alice"), Timestamp::from_millis(5));
    let own = store.found_team(&alice, team("team_1"), at).await.unwrap().team;
    store.add_member(&own, member("bob", 6)).await.unwrap();
    assert!(store.remove_member(&own, alice.login()).await.unwrap());
    let next = store.found_team(&alice, team("team_2"), at).await.unwrap().team;
    assert_eq!(next, team("team_2"));
    assert_eq!(store.found_team(&alice, team("team_3"), at).await.unwrap().team, next, "and stays on it");
    assert_eq!(listed(store, own.as_str()).await, [("bob".to_owned(), None)]);
    // Nor once everybody has left it: what is in it is not hers either.
    assert!(store.remove_member(&next, alice.login()).await.unwrap());
    assert!(store.remove_member(&own, &login("bob")).await.unwrap());
    assert_eq!(store.found_team(&alice, team("team_4"), at).await.unwrap().team, team("team_4"));
}

pub async fn keeps_a_teams_last_member_and_all_that_is_theirs(store: &impl AccountStore) {
    for of in ["team_a", "team_b"] {
        store.add_member(&team(of), member("octocat", 1)).await.unwrap();
    }
    add_token(store, "team_a", "octocat", "octocats").await;
    removes(store, "octocat", Removal::Last).await;
    assert_eq!(store.members(&team("team_a")).await.unwrap(), [member("octocat", 1)]);
    assert_eq!(token_of(store, "octocats").await.as_deref(), Some("octocat"), "nothing of it was done");
    removes(store, "hubot", Removal::NotThere).await;
    store.add_member(&team("team_a"), member("hubot", 2)).await.unwrap();
    removes(store, "octocat", Removal::Done).await;
    assert_eq!(token_of(store, "octocats").await, None, "as when removed any other way");
    removes(store, "octocat", Removal::NotThere).await;
    removes(store, "hubot", Removal::Last).await;
    assert_eq!(store.members(&team("team_b")).await.unwrap().len(), 1, "another team's are its own");
}

/// Asks for `name` to be removed from team_a, unless they are the last there: what came of it.
async fn removes(store: &impl AccountStore, name: &str, came: Removal) {
    let removal = store.remove_unless_last(&team("team_a"), &login(name)).await.unwrap();
    assert_eq!(removal, came, "{name}");
}

/// Two who remove each other, and one who leaves as the other is removed: somebody is left to act for the team.
pub async fn of_members_who_remove_each_other_at_once_one_stays(store: &impl AccountStore) {
    let (alice, bob) = (login("alice"), login("bob"));
    for round in 0..8 {
        let of = team(&format!("team_{round}"));
        for name in ["alice", "bob"] {
            store.add_member(&of, member(name, 1)).await.unwrap();
        }
        let both = vec![store.remove_unless_last(&of, &alice), store.remove_unless_last(&of, &bob)];
        let mut came: Vec<Removal> =
            crate::all_at_once(both).await.into_iter().map(|removal| removal.unwrap()).collect();
        came.sort_by_key(|removal| *removal == Removal::Last);
        assert_eq!(came, [Removal::Done, Removal::Last]);
        assert_eq!(store.members(&of).await.unwrap().len(), 1);
    }
}

pub async fn a_login_a_policy_names_is_the_first_account_that_comes_under_it(store: &impl AccountStore) {
    let project = |id: &str| ProjectId::parse(id).unwrap();
    let (shop, blog) = (project("prj_shop"), project("prj_blog"));
    let (alice, taker) = (account(7, "alice"), account(9, "alice"));
    assert!(store.is_named(&shop, &alice).await.unwrap());
    assert!(store.is_named(&shop, &alice).await.unwrap(), "and the next time");
    assert!(!store.is_named(&shop, &taker).await.unwrap(), "the login changed hands");
    assert!(store.is_named(&blog, &taker).await.unwrap(), "another project's policy means its own");
    store.forget_named(&shop, alice.login()).await.unwrap();
    assert!(store.is_named(&shop, &taker).await.unwrap(), "named again since");
    assert!(!store.is_named(&shop, &alice).await.unwrap());
}
