//! The `TellsOfDomains` contract (decision 0182, `specs/tla/StepTold.tla`):
//! `weft_testkit::tells_of_domains_contract!(((domains, activity), guard))`, or `(async make(), run)`, the domains and
//! the activity log of one store. It looks in the log right after the step, with no call in between: nothing may be left
//! to its caller.

use weft_domain::{CustomDomain, MOST_DOMAINS, ProjectId, TeamId};
use weft_ports::{ActivityStore, AlertStore, DomainStore, DomainStoreError, TellsOfDomains};

use super::domain_store::{domain, project};
use super::tells_of_servers::{confirmed, said, unwritable, word};
use crate::all_at_once;

/// www.shop.example, held by a project of the team that is told.
async fn held(store: &impl DomainStore) -> (CustomDomain, ProjectId) {
    let (www, shop) = (domain("www.shop.example"), project("prj_shop"));
    store.add(&shop, &www).await.unwrap();
    (www, shop)
}

/// `StepToldMC.must-fail-split.cfg`.
pub async fn a_domain_that_moves_has_its_entry_right_after_it<S, A>((store, log): &(S, A))
where
    S: TellsOfDomains<A>,
    A: ActivityStore + AlertStore,
{
    let (www, shop) = held(store).await;
    let theirs = project("prj_theirs");
    assert!(store.move_to_telling(log, &www, &shop, &theirs, Some(&word(7, "www left"))).await.unwrap());
    assert_eq!(said(log).await, ["www left"], "in the log of the team it left");
    let other = TeamId::parse("team_other").unwrap();
    assert!(log.recent(&other, 9).await.unwrap().is_empty(), "and in no other's");
    assert_eq!(store.all().await.unwrap(), [(www, theirs)]);
}

pub async fn a_domain_whose_project_is_gone_moves_with_no_word<S, A>((store, log): &(S, A))
where
    S: TellsOfDomains<A>,
    A: ActivityStore + AlertStore,
{
    let (www, gone) = held(store).await;
    let theirs = project("prj_theirs");
    assert!(store.move_to_telling(log, &www, &gone, &theirs, None).await.unwrap());
    assert_eq!(store.all().await.unwrap(), [(www, theirs)]);
    assert!(said(log).await.is_empty());
}

/// `StepToldMC.must-fail-blind.cfg`.
pub async fn a_domain_that_does_not_move_writes_nothing<S, A>((store, log): &(S, A))
where
    S: TellsOfDomains<A>,
    A: ActivityStore + AlertStore,
{
    let (www, shop) = held(store).await;
    let (blog, theirs, lost) = (project("prj_blog"), project("prj_theirs"), word(7, "www left"));
    let changed_hands = store.move_to_telling(log, &www, &blog, &theirs, Some(&lost)).await;
    assert_eq!(changed_hands, Ok(false), "blog holds it no more");
    for n in 0..MOST_DOMAINS {
        store.add(&theirs, &domain(&format!("d{n}.theirs.example"))).await.unwrap();
    }
    let full = store.move_to_telling(log, &www, &shop, &theirs, Some(&lost)).await;
    assert_eq!(full, Err(DomainStoreError::TooMany));
    assert_eq!(store.list(&shop).await.unwrap(), [www]);
    assert_eq!(store.list(&theirs).await.unwrap().len(), MOST_DOMAINS);
    assert!(said(log).await.is_empty());
}

pub async fn of_two_teams_at_once_one_alone_gets_the_domain_and_one_entry_is_written<S, A>(
    (store, log): &(S, A),
) where
    S: TellsOfDomains<A>,
    A: ActivityStore + AlertStore,
{
    let (www, shop) = held(store).await;
    let takers = [("prj_blog", word(7, "to the first")), ("prj_theirs", word(7, "to the second"))];
    let calls = takers.iter().map(async |(to, word)| {
        store.move_to_telling(log, &www, &shop, &project(to), Some(word)).await.unwrap()
    });
    let moved = all_at_once(calls.collect()).await;
    let (to, told) = match moved[..] {
        [true, false] => &takers[0],
        [false, true] => &takers[1],
        _ => panic!("one alone moves it: {moved:?}"),
    };
    assert_eq!(store.all().await.unwrap(), [(www, project(to))]);
    assert_eq!(said(log).await, [told.entry.what.as_str()], "by the one that got it");
}

/// So that adding it again finds it still to be moved, and tells of it.
pub async fn a_domain_stays_where_it_was_when_the_word_cannot_be_written<S, A>((store, log): &(S, A))
where
    S: TellsOfDomains<A>,
    A: ActivityStore + AlertStore,
{
    let (www, shop) = held(store).await;
    confirmed(log).await;
    let theirs = project("prj_theirs");
    let lost = unwritable(7, "lost");
    store.move_to_telling(log, &www, &shop, &theirs, Some(&lost)).await.unwrap_err();
    assert_eq!(store.all().await.unwrap(), [(www.clone(), shop.clone())]);
    assert!(said(log).await.is_empty(), "no half of the word is kept");
    assert!(store.move_to_telling(log, &www, &shop, &theirs, Some(&word(8, "www left"))).await.unwrap());
    assert_eq!(store.all().await.unwrap(), [(www, theirs)]);
    assert_eq!(said(log).await, ["www left"]);
}

#[macro_export]
macro_rules! tells_of_domains_contract {
    (async $make:expr, $run:path) => {
        mod tells_of_domains_contract {
            #[allow(unused_imports)]
            use super::*;
            $crate::__tells_of_domains_cases!(async $make, $run);
        }
    };
    ($make:expr) => {
        mod tells_of_domains_contract {
            #[allow(unused_imports)]
            use super::*;
            $crate::__tells_of_domains_cases!(sync $make);
        }
    };
}

#[doc(hidden)]
#[macro_export]
macro_rules! __tells_of_domains_cases {
    ($($how:tt)+) => {
        $crate::__contract_cases!(tells_of_domains; $($how)+;
            a_domain_that_moves_has_its_entry_right_after_it,
            a_domain_whose_project_is_gone_moves_with_no_word,
            a_domain_that_does_not_move_writes_nothing,
            of_two_teams_at_once_one_alone_gets_the_domain_and_one_entry_is_written,
            a_domain_stays_where_it_was_when_the_word_cannot_be_written);
    };
}
