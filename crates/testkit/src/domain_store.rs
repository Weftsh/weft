//! The `DomainStore` and `TellsOfDomains` contract: `weft_testkit::domain_store_contract!(((store, activity), guard))`, the
//! domains and the activity log of one store.

use weft_domain::{CustomDomain, MOST_DOMAINS, ProjectId};
use weft_ports::{ActivityStore, AlertStore, DomainStoreError, TellsOfDomains};

use super::tells_of_servers::{confirmed, said, unwritable, word};

fn project(id: &str) -> ProjectId {
    ProjectId::parse(id).unwrap()
}

fn domain(name: &str) -> CustomDomain {
    CustomDomain::parse(name, &[]).unwrap()
}

pub async fn lists_a_projects_domains_and_every_domain<S, A>((store, _): &(S, A))
where
    S: TellsOfDomains<A>,
    A: ActivityStore + AlertStore,
{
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

pub async fn gives_a_domain_to_one_project_only<S, A>((store, _): &(S, A))
where
    S: TellsOfDomains<A>,
    A: ActivityStore + AlertStore,
{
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

pub async fn removes_only_the_projects_own_domain<S, A>((store, _): &(S, A))
where
    S: TellsOfDomains<A>,
    A: ActivityStore + AlertStore,
{
    store.add(&project("prj_shop"), &domain("www.shop.example")).await.unwrap();
    assert!(!store.remove(&project("prj_blog"), &domain("www.shop.example")).await.unwrap());
    assert_eq!(store.all().await.unwrap().len(), 1);
    assert!(store.remove(&project("prj_shop"), &domain("www.shop.example")).await.unwrap());
    assert!(!store.remove(&project("prj_shop"), &domain("www.shop.example")).await.unwrap());
    assert!(store.all().await.unwrap().is_empty());
}

pub async fn moves_a_domain_only_from_the_project_holding_it<S, A>((store, log): &(S, A))
where
    S: TellsOfDomains<A>,
    A: ActivityStore + AlertStore,
{
    let (www, left) = (domain("www.shop.example"), word(10, "it left"));
    let (shop, blog, other) = (project("prj_shop"), project("prj_blog"), project("prj_other"));
    store.add(&shop, &www).await.unwrap();
    assert!(!store.move_to(log, &www, &blog, &other, Some(&left)).await.unwrap(), "not blog's to give");
    assert_eq!(store.all().await.unwrap(), [(www.clone(), shop.clone())]);
    assert!(store.move_to(log, &www, &shop, &blog, Some(&left)).await.unwrap());
    assert_eq!(store.all().await.unwrap(), [(www.clone(), blog.clone())]);
    assert!(store.list(&shop).await.unwrap().is_empty());
    // A second move from the holder before the first: the first has moved it, so it is no longer shop's to give.
    assert!(!store.move_to(log, &www, &shop, &other, Some(&left)).await.unwrap());
    assert_eq!(store.all().await.unwrap(), [(www, blog.clone())]);
    let unheld = domain("nowhere.example");
    assert!(!store.move_to(log, &unheld, &shop, &blog, Some(&left)).await.unwrap(), "held by nobody");
    assert_eq!(store.all().await.unwrap().len(), 1, "a move adds nothing");
}

pub async fn tells_of_a_domain_that_left_as_it_moves_and_once<S, A>((store, log): &(S, A))
where
    S: TellsOfDomains<A>,
    A: ActivityStore + AlertStore,
{
    let (www, left) = (domain("www.shop.example"), word(10, "it left"));
    let (shop, blog, other) = (project("prj_shop"), project("prj_blog"), project("prj_other"));
    store.add(&shop, &www).await.unwrap();
    assert!(!store.move_to(log, &www, &blog, &other, Some(&left)).await.unwrap(), "not blog's to give");
    assert!(said(log).await.is_empty(), "nothing left anyone");
    assert!(store.move_to(log, &www, &shop, &blog, Some(&left)).await.unwrap());
    assert!(!store.move_to(log, &www, &shop, &other, Some(&left)).await.unwrap(), "moved already");
    assert!(store.move_to(log, &www, &blog, &other, None).await.unwrap(), "from a project that is no more");
    assert_eq!(said(log).await, ["it left"]);
}

/// A domain whose leaving cannot be told stays where it is, for the add that is asked again to move and tell.
pub async fn moves_no_domain_when_the_word_cannot_be_written<S, A>((store, log): &(S, A))
where
    S: TellsOfDomains<A>,
    A: ActivityStore + AlertStore,
{
    confirmed(log).await;
    let (www, shop, blog) = (domain("www.shop.example"), project("prj_shop"), project("prj_blog"));
    store.add(&shop, &www).await.unwrap();
    store.move_to(log, &www, &shop, &blog, Some(&unwritable(10, "lost"))).await.unwrap_err();
    assert_eq!(store.holder(&www).await.unwrap(), Some(shop.clone()), "where it was");
    assert!(store.move_to(log, &www, &shop, &blog, Some(&word(11, "it left"))).await.unwrap());
    assert_eq!(store.holder(&www).await.unwrap(), Some(blog));
    assert_eq!(said(log).await, ["it left"]);
}

pub async fn finds_the_project_that_holds_a_domain<S, A>((store, _): &(S, A))
where
    S: TellsOfDomains<A>,
    A: ActivityStore + AlertStore,
{
    let www = domain("www.shop.example");
    store.add(&project("prj_shop"), &www).await.unwrap();
    store.add(&project("prj_blog"), &domain("blog.example")).await.unwrap();
    assert_eq!(store.holder(&www).await.unwrap(), Some(project("prj_shop")));
    assert_eq!(store.holder(&domain("shop.example")).await.unwrap(), None, "a domain above it is another");
    store.remove(&project("prj_shop"), &www).await.unwrap();
    assert_eq!(store.holder(&www).await.unwrap(), None);
}

pub async fn gives_a_project_no_more_than_its_most<S, A>((store, log): &(S, A))
where
    S: TellsOfDomains<A>,
    A: ActivityStore + AlertStore,
{
    let shop = project("prj_shop");
    for n in 1..MOST_DOMAINS {
        store.add(&shop, &domain(&format!("d{n}.shop.example"))).await.unwrap();
    }
    store.add(&project("prj_blog"), &domain("blog.example")).await.unwrap();
    // Two at once for the last place: one has it.
    let (one, other) = (domain("one.shop.example"), domain("other.shop.example"));
    let mut added = crate::all_at_once(vec![store.add(&shop, &one), store.add(&shop, &other)]).await;
    added.sort_by_key(Result::is_err);
    assert_eq!(added, [Ok(()), Err(DomainStoreError::TooMany)]);
    // Nor by moving one here, which stays where it was; and one held already is told as that.
    let left = word(10, "it left");
    let moved = store.move_to(log, &domain("blog.example"), &project("prj_blog"), &shop, Some(&left)).await;
    assert_eq!(moved, Err(DomainStoreError::TooMany));
    assert!(said(log).await.is_empty(), "nothing left anyone");
    assert_eq!(store.list(&project("prj_blog")).await.unwrap(), [domain("blog.example")]);
    assert!(matches!(store.add(&shop, &domain("blog.example")).await, Err(DomainStoreError::Taken { .. })));
    assert_eq!(store.list(&shop).await.unwrap().len(), MOST_DOMAINS);
    // One gone makes room for one.
    assert!(store.remove(&shop, &domain("d1.shop.example")).await.unwrap());
    store.add(&shop, &domain("last.shop.example")).await.unwrap();
}

#[macro_export]
macro_rules! domain_store_contract {
    (async $make:expr, $run:path) => {
        mod domain_store_contract {
            #[allow(unused_imports)]
            use super::*;
            $crate::__contract_cases!(domain_store; async $make, $run; lists_a_projects_domains_and_every_domain,
                gives_a_domain_to_one_project_only, removes_only_the_projects_own_domain,
                moves_a_domain_only_from_the_project_holding_it, tells_of_a_domain_that_left_as_it_moves_and_once,
                moves_no_domain_when_the_word_cannot_be_written, finds_the_project_that_holds_a_domain,
                gives_a_project_no_more_than_its_most);
        }
    };
    ($make:expr) => {
        mod domain_store_contract {
            #[allow(unused_imports)]
            use super::*;
            $crate::__contract_cases!(domain_store; sync $make; lists_a_projects_domains_and_every_domain,
                gives_a_domain_to_one_project_only, removes_only_the_projects_own_domain,
                moves_a_domain_only_from_the_project_holding_it, tells_of_a_domain_that_left_as_it_moves_and_once,
                moves_no_domain_when_the_word_cannot_be_written, finds_the_project_that_holds_a_domain,
                gives_a_project_no_more_than_its_most);
        }
    };
}
