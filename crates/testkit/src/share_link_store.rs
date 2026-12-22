//! The `ShareLinkStore` contract: `weft_testkit::share_link_store_contract!((store, guard))`.

use weft_domain::{ProjectId, Revocation, ShareLinkRecord, Timestamp};
use weft_ports::{ShareLinkStore, ShareLinkStoreError};

fn project(id: &str) -> ProjectId {
    ProjectId::parse(id).unwrap()
}

/// A link to feature/login, made at `made_at` by octocat and running out at `expires_at`.
pub fn link(id: &str, made_at: u64, expires_at: u64) -> ShareLinkRecord {
    ShareLinkRecord {
        id: id.to_owned(),
        branch: "feature/login".to_owned(),
        made_by: "octocat".to_owned(),
        made_at: Timestamp::from_millis(made_at),
        expires_at: Timestamp::from_millis(expires_at),
        revoked: None,
    }
}

/// As many as a project may have, for the cases that are about something else.
const ANY: (usize, Timestamp) = (100, Timestamp::from_millis(0));

fn revoked(mut link: ShareLinkRecord, by: &str, at: u64) -> ShareLinkRecord {
    link.revoked = Some(Revocation { by: by.to_owned(), at: Timestamp::from_millis(at) });
    link
}

pub async fn lists_a_projects_links_newest_first_until_they_run_out(store: &impl ShareLinkStore) {
    store.add(&project("prj_shop"), link("shl_a", 1, 100), ANY).await.unwrap();
    store.add(&project("prj_shop"), link("shl_b", 2, 50), ANY).await.unwrap();
    store.add(&project("prj_blog"), link("shl_c", 3, 100), ANY).await.unwrap();
    let at = |millis| Timestamp::from_millis(millis);
    assert_eq!(
        store.list(&project("prj_shop"), at(0)).await.unwrap(),
        [link("shl_b", 2, 50), link("shl_a", 1, 100)]
    );
    assert_eq!(
        store.list(&project("prj_shop"), at(50)).await.unwrap(),
        [link("shl_a", 1, 100)],
        "b ran out at 50"
    );
    assert_eq!(store.list(&project("prj_none"), at(0)).await.unwrap(), []);
}

pub async fn revokes_only_the_projects_own_link_and_keeps_the_first_revocation(store: &impl ShareLinkStore) {
    store.add(&project("prj_shop"), link("shl_a", 1, 100), ANY).await.unwrap();
    let at = |millis| Timestamp::from_millis(millis);
    assert_eq!(store.revoke(&project("prj_blog"), "shl_a", "hubot", at(5)).await.unwrap(), None);
    assert_eq!(store.revoke(&project("prj_shop"), "shl_none", "hubot", at(5)).await.unwrap(), None);
    let first = revoked(link("shl_a", 1, 100), "octocat", 10);
    assert_eq!(
        store.revoke(&project("prj_shop"), "shl_a", "octocat", at(10)).await.unwrap(),
        Some(first.clone())
    );
    assert_eq!(
        store.revoke(&project("prj_shop"), "shl_a", "hubot", at(20)).await.unwrap(),
        Some(first.clone()),
        "revoked again: the first revocation stands"
    );
    assert_eq!(store.list(&project("prj_shop"), at(0)).await.unwrap(), [first]);
}

pub async fn names_the_revoked_links_of_the_projects_asked_until_they_run_out(store: &impl ShareLinkStore) {
    for (of, id, expires_at) in [
        ("prj_shop", "shl_a", 100),
        ("prj_shop", "shl_b", 50),
        ("prj_shop", "shl_c", 100),
        ("prj_blog", "shl_d", 100),
    ] {
        store.add(&project(of), link(id, 1, expires_at), ANY).await.unwrap();
    }
    let at = |millis| Timestamp::from_millis(millis);
    for (of, id) in [("prj_shop", "shl_a"), ("prj_shop", "shl_b"), ("prj_blog", "shl_d")] {
        store.revoke(&project(of), id, "octocat", at(10)).await.unwrap();
    }
    let shop = || (project("prj_shop"), "shl_a".to_owned());
    let asked = [project("prj_shop"), project("prj_none")];
    assert_eq!(
        store.revoked(&asked, at(0)).await.unwrap(),
        [shop(), (project("prj_shop"), "shl_b".to_owned())],
        "revoked links of the projects asked, not shl_c, which works, nor blog's"
    );
    assert_eq!(store.revoked(&asked, at(50)).await.unwrap(), [shop()], "b runs out at 50");
    assert_eq!(store.revoked(&[], at(0)).await.unwrap(), []);
}

/// Revoked or not: a routing table may name each that has not run out.
pub async fn keeps_as_many_as_it_may_and_one_more_once_one_runs_out(store: &impl ShareLinkStore) {
    let shop = project("prj_shop");
    let full = |kept, ends| Err(ShareLinkStoreError::Full { kept, ends: Timestamp::from_millis(ends) });
    let add = |id: &'static str, ends_after| {
        store.add(&shop, link(id, 1, 100), (2, Timestamp::from_millis(ends_after)))
    };
    store.add(&project("prj_blog"), link("shl_theirs", 1, 100), ANY).await.unwrap();
    store.add(&shop, link("shl_short", 1, 50), ANY).await.unwrap();
    add("shl_a", 0).await.unwrap();
    store.revoke(&shop, "shl_a", "octocat", Timestamp::from_millis(5)).await.unwrap();
    assert_eq!(add("shl_b", 0).await, full(2, 50), "until the first of them runs out");
    let one = (1, Timestamp::from_millis(0));
    assert_eq!(
        store.add(&shop, link("shl_b", 1, 100), one).await,
        full(2, 100),
        "both must, where one is the most"
    );
    assert_eq!(
        store.list(&shop, Timestamp::from_millis(0)).await.unwrap().len(),
        2,
        "a refused link is not kept"
    );
    add("shl_b", 50).await.unwrap();
    assert_eq!(add("shl_c", 50).await, full(2, 100));
}

#[macro_export]
macro_rules! share_link_store_contract {
    (async $make:expr, $run:path) => {
        mod share_link_store_contract {
            #[allow(unused_imports)]
            use super::*;
            $crate::__contract_cases!(share_link_store; async $make, $run;
                lists_a_projects_links_newest_first_until_they_run_out,
                revokes_only_the_projects_own_link_and_keeps_the_first_revocation,
                names_the_revoked_links_of_the_projects_asked_until_they_run_out,
                keeps_as_many_as_it_may_and_one_more_once_one_runs_out);
        }
    };
    ($make:expr) => {
        mod share_link_store_contract {
            #[allow(unused_imports)]
            use super::*;
            $crate::__contract_cases!(share_link_store; sync $make;
                lists_a_projects_links_newest_first_until_they_run_out,
                revokes_only_the_projects_own_link_and_keeps_the_first_revocation,
                names_the_revoked_links_of_the_projects_asked_until_they_run_out,
                keeps_as_many_as_it_may_and_one_more_once_one_runs_out);
        }
    };
}
