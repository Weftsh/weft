//! The `TellsOfTakedowns` contract (decision 0089, `specs/tla/Takedown.tla`):
//! `weft_testkit::tells_of_takedowns_contract!(((store, activity), guard))`, or `(async make(), run)`, the reports and
//! the activity log of one store. That a restore made while the check reads is never undone is the model's; here, one
//! step after another.

use weft_domain::abuse::{ReportReason, TakenDownBy};
use weft_ports::{ActivityStore, AlertStore, TellsOfTakedowns, Word};

use super::abuse_store::{at, open_ids, project, report, takedown};
use super::tells_of_servers::{confirmed, entry, mailed_by, said, unwritable, word};

pub async fn an_operator_takedown_closes_the_projects_open_reports<S, A>((store, log): &(S, A))
where
    S: TellsOfTakedowns<A>,
    A: ActivityStore + AlertStore,
{
    let shop = report("prj_shop", ReportReason::Phishing, "https://shop.weft.test/", "My bank's page");
    store.report(shop, "abr_1", at(10)).await.unwrap();
    let blog = report("prj_blog", ReportReason::Phishing, "https://blog.weft.test/", "Another");
    store.report(blog, "abr_2", at(11)).await.unwrap();
    let down = takedown("prj_shop", TakenDownBy::Operator, "Phishing for a bank's customers", 20);
    store.take_down(log, &down, &word(20, "took it down")).await.unwrap();
    assert_eq!(open_ids(store).await, ["abr_2"]);
    assert_eq!(store.takedown_of(&project("prj_shop")).await.unwrap(), Some(down.clone()));
    assert_eq!(store.takedown_of(&project("prj_blog")).await.unwrap(), None);
    assert_eq!(store.taken_down().await.unwrap(), vec![down]);
    let again = takedown("prj_shop", TakenDownBy::Operator, "Phishing, and malware too", 30);
    store.take_down(log, &again, &word(30, "took it down again")).await.unwrap();
    assert_eq!(store.taken_down().await.unwrap(), vec![again], "taken down again: the latest reason");
    assert_eq!(said(log).await, ["took it down", "took it down again"]);
}

pub async fn lists_the_projects_taken_down_most_recent_first<S, A>((store, log): &(S, A))
where
    S: TellsOfTakedowns<A>,
    A: ActivityStore + AlertStore,
{
    let shop = takedown("prj_shop", TakenDownBy::Operator, "Phishing", 10);
    let blog = takedown("prj_blog", TakenDownBy::Check, "Listed", 20);
    store.take_down(log, &shop, &word(10, "took shop down")).await.unwrap();
    store.take_down(log, &blog, &word(20, "took blog down")).await.unwrap();
    assert_eq!(store.taken_down().await.unwrap(), vec![blog, shop.clone()]);
    let asked = [project("prj_shop"), project("prj_up")];
    assert_eq!(store.taken_down_of(&asked).await.unwrap(), vec![shop], "of those asked about alone");
    assert_eq!(store.taken_down_of(&[]).await.unwrap(), vec![]);
}

pub async fn restores_only_a_project_that_is_down<S, A>((store, log): &(S, A))
where
    S: TellsOfTakedowns<A>,
    A: ActivityStore + AlertStore,
{
    let (shop, took, back) = (project("prj_shop"), word(10, "took it down"), word(20, "put it back"));
    assert!(!store.restore(log, &shop, &back).await.unwrap());
    let down = takedown("prj_shop", TakenDownBy::Operator, "Phishing", 10);
    store.take_down(log, &down, &took).await.unwrap();
    assert!(store.restore(log, &shop, &back).await.unwrap());
    assert_eq!(store.takedown_of(&shop).await.unwrap(), None);
    assert!(store.taken_down().await.unwrap().is_empty());
    assert!(!store.restore(log, &shop, &back).await.unwrap());
    assert_eq!(said(log).await, ["took it down", "put it back"], "told once, as it was put back");
}

pub async fn the_check_takes_down_only_a_project_up_and_never_restored<S, A>((store, log): &(S, A))
where
    S: TellsOfTakedowns<A>,
    A: ActivityStore + AlertStore,
{
    let shop = project("prj_shop");
    let made = report("prj_shop", ReportReason::Phishing, "https://shop.weft.test/", "My bank's page");
    store.report(made, "abr_1", at(5)).await.unwrap();
    let (took, back) = (word(10, "took it down"), word(20, "put it back"));
    let listed = takedown("prj_shop", TakenDownBy::Check, "Google's Web Risk lists it", 10);
    assert!(store.take_down_unless_cleared(log, &listed, &took).await.unwrap());
    assert!(open_ids(store).await.is_empty(), "it closes the project's reports");
    assert_eq!(store.takedown_of(&shop).await.unwrap(), Some(listed.clone()));
    let later = takedown("prj_shop", TakenDownBy::Check, "Listed again", 20);
    assert!(!store.take_down_unless_cleared(log, &later, &took).await.unwrap(), "already down");
    assert_eq!(store.takedown_of(&shop).await.unwrap(), Some(listed));
    assert!(store.restore(log, &shop, &back).await.unwrap());
    let again = store.take_down_unless_cleared(log, &later, &took).await.unwrap();
    assert!(!again, "the operator looked and put it back");
    assert_eq!(store.takedown_of(&shop).await.unwrap(), None);
    assert_eq!(said(log).await, ["took it down", "put it back"], "what changed nothing told nobody");
}

pub async fn only_the_operator_takes_down_again_what_they_restored<S, A>((store, log): &(S, A))
where
    S: TellsOfTakedowns<A>,
    A: ActivityStore + AlertStore,
{
    let (shop, took, back) = (project("prj_shop"), word(10, "took it down"), word(20, "put it back"));
    let down = takedown("prj_shop", TakenDownBy::Operator, "Phishing", 10);
    store.take_down(log, &down, &took).await.unwrap();
    store.restore(log, &shop, &back).await.unwrap();
    let again = takedown("prj_shop", TakenDownBy::Operator, "Phishing again", 20);
    store.take_down(log, &again, &took).await.unwrap();
    assert_eq!(store.takedown_of(&shop).await.unwrap(), Some(again));
    store.restore(log, &shop, &back).await.unwrap();
    let listed = takedown("prj_shop", TakenDownBy::Check, "Listed", 30);
    let took = store.take_down_unless_cleared(log, &listed, &word(30, "took it down")).await.unwrap();
    assert!(!took, "still the operator's");
}

/// The operator's takedown whose word cannot be written is not made, and its reports stay open: they are told that it
/// failed, and asking again does both.
pub async fn an_operator_takes_nothing_down_when_the_word_cannot_be_written<S, A>((store, log): &(S, A))
where
    S: TellsOfTakedowns<A>,
    A: ActivityStore + AlertStore,
{
    confirmed(log).await;
    let shop = project("prj_shop");
    let made = report("prj_shop", ReportReason::Phishing, "https://shop.weft.test/", "My bank's page");
    store.report(made, "abr_1", at(5)).await.unwrap();
    let down = takedown("prj_shop", TakenDownBy::Operator, "Phishing", 10);
    store.take_down(log, &down, &unwritable(10, "lost")).await.unwrap_err();
    assert_eq!(store.takedown_of(&shop).await.unwrap(), None, "still up");
    assert_eq!(open_ids(store).await, ["abr_1"]);
    store.take_down(log, &down, &Word::mailed(entry(11, "took it down"))).await.unwrap();
    assert_eq!(store.takedown_of(&shop).await.unwrap(), Some(down));
    assert_eq!(said(log).await, ["took it down"]);
    assert_eq!(mailed_by(log, 11).await, ["took it down"], "mailed at once");
}

/// A takedown whose word cannot be written is not made, so that the next pass finds the project up, takes it down and
/// tells of it.
pub async fn takes_nothing_down_when_the_word_cannot_be_written<S, A>((store, log): &(S, A))
where
    S: TellsOfTakedowns<A>,
    A: ActivityStore + AlertStore,
{
    confirmed(log).await;
    let shop = project("prj_shop");
    let made = report("prj_shop", ReportReason::Phishing, "https://shop.weft.test/", "My bank's page");
    store.report(made, "abr_1", at(5)).await.unwrap();
    let listed = takedown("prj_shop", TakenDownBy::Check, "Listed", 10);
    store.take_down_unless_cleared(log, &listed, &unwritable(10, "lost")).await.unwrap_err();
    assert_eq!(store.takedown_of(&shop).await.unwrap(), None, "still up");
    assert_eq!(open_ids(store).await, ["abr_1"]);
    let took = Word::mailed(entry(11, "took it down"));
    assert!(store.take_down_unless_cleared(log, &listed, &took).await.unwrap());
    assert_eq!(said(log).await, ["took it down"]);
    assert_eq!(mailed_by(log, 11).await, ["took it down"], "mailed at once");
}

/// Nor is a project put back whose word cannot be written, so that asking again puts it back and tells of it.
pub async fn puts_nothing_back_when_the_word_cannot_be_written<S, A>((store, log): &(S, A))
where
    S: TellsOfTakedowns<A>,
    A: ActivityStore + AlertStore,
{
    confirmed(log).await;
    let shop = project("prj_shop");
    let down = takedown("prj_shop", TakenDownBy::Operator, "Phishing", 10);
    store.take_down(log, &down, &word(10, "took it down")).await.unwrap();
    store.restore(log, &shop, &unwritable(20, "lost")).await.unwrap_err();
    assert_eq!(store.takedown_of(&shop).await.unwrap(), Some(down), "still down");
    assert!(store.restore(log, &shop, &Word::mailed(entry(21, "put it back"))).await.unwrap());
    assert_eq!(said(log).await, ["took it down", "put it back"]);
    assert_eq!(mailed_by(log, 21).await, ["put it back"], "mailed at once");
}

#[macro_export]
macro_rules! tells_of_takedowns_contract {
    (async $make:expr, $run:path) => {
        mod tells_of_takedowns_contract {
            #[allow(unused_imports)]
            use super::*;
            $crate::__tells_of_takedowns_cases!(async $make, $run);
        }
    };
    ($make:expr) => {
        mod tells_of_takedowns_contract {
            #[allow(unused_imports)]
            use super::*;
            $crate::__tells_of_takedowns_cases!(sync $make);
        }
    };
}

#[doc(hidden)]
#[macro_export]
macro_rules! __tells_of_takedowns_cases {
    ($($how:tt)+) => {
        $crate::__contract_cases!(tells_of_takedowns; $($how)+;
            an_operator_takedown_closes_the_projects_open_reports,
            lists_the_projects_taken_down_most_recent_first,
            restores_only_a_project_that_is_down,
            the_check_takes_down_only_a_project_up_and_never_restored,
            only_the_operator_takes_down_again_what_they_restored,
            an_operator_takes_nothing_down_when_the_word_cannot_be_written,
            takes_nothing_down_when_the_word_cannot_be_written,
            puts_nothing_back_when_the_word_cannot_be_written);
    };
}
