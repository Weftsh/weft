use std::collections::BTreeMap;

use weft_domain::ServerId;
use weft_domain::marketplace::{ServiceChange, ServiceStatus};
use weft_testkit::block_on;

use super::super::tests::{World, team};
use super::{HeardOfServices, SaidOfService, WordOnService, is_news};

fn srv_1() -> ServerId {
    ServerId::parse("srv_1").unwrap()
}

/// A server says all of its words again each minute: those that say what is known ask the store for nothing.
#[test]
fn only_a_word_that_changes_something_is_news() {
    let mut service = World::new().seed_neon_service("shop-db");
    let stopped = |why: &str| ServiceChange::Stopped(why.to_owned());
    let progress = |step: &str| ServiceChange::Progress(step.to_owned());
    assert!(!is_news(&service, &srv_1(), &ServiceChange::Started { port: 5432 }), "it runs");
    assert!(!is_news(&service, &srv_1(), &progress("starting")), "a late word");
    assert!(is_news(&service, &srv_1(), &stopped("it ended")));
    assert!(!is_news(&service, &ServerId::parse("srv_2").unwrap(), &stopped("it ended")), "not on it");
    service.apply(&srv_1(), stopped("it ended")).unwrap();
    assert!(is_news(&service, &srv_1(), &progress("starting")));
    service.apply(&srv_1(), progress("starting")).unwrap();
    assert!(!is_news(&service, &srv_1(), &progress("starting")), "said again");
}

/// One word on a service of the server's own.
fn heard(changed: bool) -> HeardOfServices {
    HeardOfServices { its_own: 1, changed }
}

#[test]
fn what_is_told_and_heard_is_of_one_server() {
    let world = World::new();
    let service = world.seed_neon_service("shop-db");
    let marketplace = world.marketplace();
    let told = block_on(marketplace.on_server(&team(), &srv_1())).unwrap();
    let [one] = &told.to_run[..] else { panic!("one service: {told:?}") };
    let variables = one.variables();
    let password = &variables["POSTGRES_PASSWORD"];
    assert!(!password.is_empty() && !format!("{told:?}").contains(password), "{told:?}");

    let srv_2 = ServerId::parse("srv_2").unwrap();
    assert!(block_on(marketplace.on_server(&team(), &srv_2)).unwrap().to_run.is_empty());
    let stands = SaidOfService::Stands(ServiceChange::Stopped("it ended".to_owned()));
    let word = WordOnService { stands: Some(stands), ended: None };
    let words = BTreeMap::from([(service.id, word)]);
    let none = |gone| panic!("no service is deleted: {gone:?}");
    let status = || block_on(marketplace.show(&team(), "shop-db")).unwrap().service.status;
    assert_eq!(
        block_on(marketplace.heard(&team(), &srv_2, words.clone(), &none)),
        Ok(HeardOfServices::default())
    );
    assert_eq!(status(), ServiceStatus::Running);
    assert_eq!(block_on(marketplace.heard(&team(), &srv_1(), words.clone(), &none)), Ok(heard(true)));
    assert_eq!(status(), ServiceStatus::Stopped);
    assert_eq!(block_on(marketplace.heard(&team(), &srv_1(), words, &none)), Ok(heard(false)), "said again");
}
