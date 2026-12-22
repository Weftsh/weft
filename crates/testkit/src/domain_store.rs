//! The `DomainStore` contract: `weft_testkit::domain_store_contract!((store, guard))`.

use weft_domain::{CustomDomain, ProjectId};
use weft_ports::{DomainStore, DomainStoreError};

fn project(id: &str) -> ProjectId {
    ProjectId::parse(id).unwrap()
}

fn domain(name: &str) -> CustomDomain {
    CustomDomain::parse(name, &[]).unwrap()
}

pub async fn lists_a_projects_domains_and_every_domain(store: &impl DomainStore) {
    store.add(&project("prj_shop"), &domain("www.shop.example")).await.unwrap();
    store.add(&project("prj_shop"), &domain("shop.example")).await.unwrap();
    store.add(&project("prj_blog"), &domain("blog.example")).await.unwrap();
    assert_eq!(
        store.list(&project("prj_shop")).await.unwrap(),
        [domain("shop.example"), domain("www.shop.example")]
    );
    assert_eq!(
        store.all().await.unwrap(),
        [
            (domain("blog.example"), project("prj_blog")),
            (domain("shop.example"), project("prj_shop")),
            (domain("www.shop.example"), project("prj_shop")),
        ]
    );
    let asked = [project("prj_shop"), project("prj_none")];
    assert_eq!(
        store.of_projects(&asked).await.unwrap(),
        [(domain("shop.example"), project("prj_shop")), (domain("www.shop.example"), project("prj_shop"))],
        "a team's projects' own, sorted by domain"
    );
    assert_eq!(store.of_projects(&[]).await.unwrap(), []);
}

pub async fn gives_a_domain_to_one_project_only(store: &impl DomainStore) {
    store.add(&project("prj_shop"), &domain("www.shop.example")).await.unwrap();
    let taken = store.add(&project("prj_blog"), &domain("www.shop.example")).await;
    assert_eq!(
        taken,
        Err(DomainStoreError::Taken { domain: domain("www.shop.example"), project: project("prj_shop") })
    );
    let again = store.add(&project("prj_shop"), &domain("www.shop.example")).await;
    assert!(matches!(again, Err(DomainStoreError::Taken { .. })));
    assert!(store.list(&project("prj_blog")).await.unwrap().is_empty());
}

pub async fn removes_only_the_projects_own_domain(store: &impl DomainStore) {
    store.add(&project("prj_shop"), &domain("www.shop.example")).await.unwrap();
    assert!(!store.remove(&project("prj_blog"), &domain("www.shop.example")).await.unwrap());
    assert_eq!(store.all().await.unwrap().len(), 1);
    assert!(store.remove(&project("prj_shop"), &domain("www.shop.example")).await.unwrap());
    assert!(!store.remove(&project("prj_shop"), &domain("www.shop.example")).await.unwrap());
    assert!(store.all().await.unwrap().is_empty());
}

pub async fn moves_a_domain_only_from_the_project_holding_it(store: &impl DomainStore) {
    let www = domain("www.shop.example");
    store.add(&project("prj_shop"), &www).await.unwrap();
    assert!(
        !store.move_to(&www, &project("prj_blog"), &project("prj_other")).await.unwrap(),
        "not blog's to give"
    );
    assert_eq!(store.all().await.unwrap(), [(www.clone(), project("prj_shop"))]);
    assert!(store.move_to(&www, &project("prj_shop"), &project("prj_blog")).await.unwrap());
    assert_eq!(store.all().await.unwrap(), [(www.clone(), project("prj_blog"))]);
    assert!(store.list(&project("prj_shop")).await.unwrap().is_empty());
    // A second move from the holder before the first: the first has moved it, so it is no longer shop's to give.
    assert!(!store.move_to(&www, &project("prj_shop"), &project("prj_other")).await.unwrap());
    assert_eq!(store.all().await.unwrap(), [(www, project("prj_blog"))]);
    let unheld = domain("nowhere.example");
    assert!(
        !store.move_to(&unheld, &project("prj_shop"), &project("prj_blog")).await.unwrap(),
        "held by nobody"
    );
    assert_eq!(store.all().await.unwrap().len(), 1, "a move adds nothing");
}

pub async fn finds_the_project_that_holds_a_domain(store: &impl DomainStore) {
    let www = domain("www.shop.example");
    store.add(&project("prj_shop"), &www).await.unwrap();
    store.add(&project("prj_blog"), &domain("blog.example")).await.unwrap();
    assert_eq!(store.holder(&www).await.unwrap(), Some(project("prj_shop")));
    assert_eq!(store.holder(&domain("shop.example")).await.unwrap(), None, "a domain above it is another");
    store.remove(&project("prj_shop"), &www).await.unwrap();
    assert_eq!(store.holder(&www).await.unwrap(), None);
}

#[macro_export]
macro_rules! domain_store_contract {
    (async $make:expr, $run:path) => {
        mod domain_store_contract {
            #[allow(unused_imports)]
            use super::*;
            $crate::__contract_cases!(domain_store; async $make, $run; lists_a_projects_domains_and_every_domain,
                gives_a_domain_to_one_project_only, removes_only_the_projects_own_domain,
                moves_a_domain_only_from_the_project_holding_it, finds_the_project_that_holds_a_domain);
        }
    };
    ($make:expr) => {
        mod domain_store_contract {
            #[allow(unused_imports)]
            use super::*;
            $crate::__contract_cases!(domain_store; sync $make; lists_a_projects_domains_and_every_domain,
                gives_a_domain_to_one_project_only, removes_only_the_projects_own_domain,
                moves_a_domain_only_from_the_project_holding_it, finds_the_project_that_holds_a_domain);
        }
    };
}
