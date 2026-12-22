//! The `InvitationStore` contract: `weft_testkit::invitation_store_contract!((store, guard))`, or `(async make(), run)`.

use weft_domain::{GitHubAccount, Invitation, Membership, Timestamp};
use weft_ports::InvitationStore;

use crate::account_store::{account, login, member, signs_in, team, teams};

fn asked(of: &str, name: &str, at: u64) -> Invitation {
    let at = Timestamp::from_millis(at);
    Invitation { team: team(of), login: login(name), github_id: None, by: "octocat".to_owned(), at }
}

/// Whether `account` said yes to `of`'s invitation at `at`.
async fn joins(store: &impl InvitationStore, account: &GitHubAccount, of: &str, at: u64) -> bool {
    let joined = store.accept(account, &team(of), Timestamp::from_millis(at)).await.unwrap();
    let place = Membership { team: team(of), login: account.login().clone() };
    assert!(joined.as_ref().is_none_or(|on| *on == place), "{joined:?}");
    joined.is_some()
}

pub async fn asks_someone_once_and_puts_them_on_no_team_for_it(store: &impl InvitationStore) {
    let bob = account(8, "bob");
    assert!(store.invite(asked("team_b", "bob", 1)).await.unwrap());
    assert!(!store.invite(asked("team_b", "bob", 2)).await.unwrap(), "asked already");
    assert_eq!(store.members(&team("team_b")).await.unwrap(), [], "nobody is on it for being asked");
    assert_eq!(teams(store, &bob).await, []);
    assert_eq!(store.invitations(&team("team_b")).await.unwrap(), [asked("team_b", "bob", 1)]);
    for name in ["bob", "alice"] {
        assert!(store.invite(asked("team_a", name, 3)).await.unwrap());
    }
    let logins = store.invitations(&team("team_a")).await.unwrap().into_iter().map(|i| i.login);
    assert!(logins.eq([login("alice"), login("bob")]));
    assert_eq!(store.invited(&bob).await.unwrap(), [asked("team_b", "bob", 1), asked("team_a", "bob", 3)]);
}

pub async fn someone_asked_is_on_the_team_once_they_say_yes(store: &impl InvitationStore) {
    let bob = account(8, "bob");
    for (of, at) in [("team_b", 1), ("team_a", 3)] {
        store.invite(asked(of, "bob", at)).await.unwrap();
    }
    assert!(joins(store, &bob, "team_a", 5).await);
    assert!(joins(store, &bob, "team_b", 6).await);
    assert_eq!(store.invited(&bob).await.unwrap(), []);
    assert_eq!(teams(store, &bob).await, [team("team_a"), team("team_b")], "as they joined, not as asked");
    let [on] = &store.members(&team("team_b")).await.unwrap()[..] else { panic!("one member") };
    assert_eq!((on.login.as_str(), on.github_id, on.added_at.as_millis()), ("bob", Some(8), 6));
}

/// The attack: GitHub gives the invited login to somebody else once its account is renamed or deleted.
pub async fn an_invitation_is_for_the_first_account_to_sign_in_under_its_login(store: &impl InvitationStore) {
    store.invite(asked("team_a", "alice", 1)).await.unwrap();
    signs_in(store, &account(7, "alice"), 100).await;
    signs_in(store, &account(9, "alice"), 200).await;
    let taker = account(9, "alice");
    assert_eq!(store.invited(&taker).await.unwrap(), []);
    assert!(!joins(store, &taker, "team_a", 201).await);
    // And it is still hers, whatever her login is now.
    let alice = account(7, "alice-dev");
    assert_eq!(store.invited(&alice).await.unwrap().len(), 1);
    assert!(joins(store, &alice, "team_a", 202).await);
}

pub async fn asks_an_account_that_is_signed_in_and_nobody_who_is_on_the_team(store: &impl InvitationStore) {
    signs_in(store, &account(7, "alice"), 100).await;
    assert!(store.invite(asked("team_a", "alice", 99)).await.unwrap());
    assert_eq!(store.invited(&account(9, "alice")).await.unwrap(), [], "somebody else under her login");
    assert!(joins(store, &account(7, "alice"), "team_a", 99).await);
    assert!(!store.invite(asked("team_a", "alice", 99)).await.unwrap(), "she is on it");
    signs_in(store, &account(7, "alice"), 300).await;
    signs_in(store, &account(8, "bob"), 300).await;
    store.add_member(&team("team_a"), member("bob", 200)).await.unwrap();
    assert!(!store.invite(asked("team_a", "bob", 200)).await.unwrap());
}

pub async fn nobody_says_yes_to_an_invitation_that_was_taken_back(store: &impl InvitationStore) {
    let bob = account(8, "bob");
    for of in ["team_a", "team_b"] {
        store.invite(asked(of, "bob", 1)).await.unwrap();
    }
    assert!(store.remove_member(&team("team_a"), bob.login()).await.unwrap(), "taken back");
    assert!(!store.remove_member(&team("team_a"), bob.login()).await.unwrap(), "once");
    assert!(!joins(store, &bob, "team_a", 2).await);
    assert_eq!(teams(store, &bob).await, []);
    // Added outright meanwhile, by the operator: on the team, with nothing left to say yes to.
    assert!(store.add_member(&team("team_b"), member("bob", 3)).await.unwrap());
    assert_eq!(store.invited(&bob).await.unwrap(), []);
    assert_eq!(store.invitations(&team("team_b")).await.unwrap(), []);
    assert_eq!(teams(store, &bob).await, [team("team_b")]);
}

pub async fn an_invitation_is_said_yes_to_once_however_often_it_is_asked(store: &impl InvitationStore) {
    let bob = account(8, "bob");
    store.invite(asked("team_a", "bob", 1)).await.unwrap();
    let answers = crate::all_at_once((2..5).map(|at| joins(store, &bob, "team_a", at)).collect()).await;
    assert_eq!(answers.into_iter().filter(|yes| *yes).count(), 1);
    assert_eq!(teams(store, &bob).await, [team("team_a")]);
}

#[macro_export]
macro_rules! invitation_store_contract {
    (async $make:expr, $run:path) => {
        mod invitation_store_contract {
            #[allow(unused_imports)]
            use super::*;
            $crate::__contract_cases!(invitation_store; async $make, $run;
                asks_someone_once_and_puts_them_on_no_team_for_it,
                someone_asked_is_on_the_team_once_they_say_yes,
                an_invitation_is_for_the_first_account_to_sign_in_under_its_login,
                asks_an_account_that_is_signed_in_and_nobody_who_is_on_the_team,
                nobody_says_yes_to_an_invitation_that_was_taken_back,
                an_invitation_is_said_yes_to_once_however_often_it_is_asked);
        }
    };
    ($make:expr) => {
        mod invitation_store_contract {
            #[allow(unused_imports)]
            use super::*;
            $crate::__contract_cases!(invitation_store; sync $make;
                asks_someone_once_and_puts_them_on_no_team_for_it,
                someone_asked_is_on_the_team_once_they_say_yes,
                an_invitation_is_for_the_first_account_to_sign_in_under_its_login,
                asks_an_account_that_is_signed_in_and_nobody_who_is_on_the_team,
                nobody_says_yes_to_an_invitation_that_was_taken_back,
                an_invitation_is_said_yes_to_once_however_often_it_is_asked);
        }
    };
}
