//! The `AppKeyStore` contract: `weft_testkit::app_key_store_contract!((store, guard))`.

use weft_domain::{ProductionKey, ProjectId, RevisionId, Rotation, Timestamp};
use weft_ports::AppKeyStore;

fn project(id: &str) -> ProjectId {
    ProjectId::parse(id).unwrap()
}

fn revision(id: &str) -> RevisionId {
    RevisionId::parse(id).unwrap()
}

fn rotated(generation: u32, by: &str, at: u64) -> ProductionKey {
    ProductionKey {
        generation,
        rotated: Some(Rotation { by: by.to_owned(), at: Timestamp::from_millis(at) }),
    }
}

pub async fn a_project_never_rotated_holds_generation_zero(store: &impl AppKeyStore) {
    assert_eq!(store.production(&project("prj_shop")).await.unwrap(), ProductionKey::default());
}

pub async fn each_rotation_moves_the_generation_on_and_says_who_rotated_it_last(store: &impl AppKeyStore) {
    let (shop, at) = (project("prj_shop"), Timestamp::from_millis);
    assert_eq!(store.rotate(&shop, "octocat", at(10)).await.unwrap(), rotated(1, "octocat", 10));
    assert_eq!(store.rotate(&shop, "hubot", at(20)).await.unwrap(), rotated(2, "hubot", 20));
    assert_eq!(store.production(&shop).await.unwrap(), rotated(2, "hubot", 20));
    assert_eq!(
        store.production(&project("prj_blog")).await.unwrap(),
        ProductionKey::default(),
        "another project's key is left as it was"
    );
}

pub async fn a_revision_keeps_the_first_generation_it_was_given(store: &impl AppKeyStore) {
    let (shop, one) = (project("prj_shop"), revision("rev_1"));
    assert_eq!(store.given(&shop, &one).await.unwrap(), None);
    assert_eq!(store.give(&shop, &one, 1).await.unwrap(), 1);
    assert_eq!(
        store.give(&shop, &one, 2).await.unwrap(),
        1,
        "built again after a rotation: the first one stands"
    );
    assert_eq!(store.given(&shop, &one).await.unwrap(), Some(1));
    assert_eq!(store.given(&shop, &revision("rev_2")).await.unwrap(), None);
    assert_eq!(
        store.give(&project("prj_blog"), &one, 0).await.unwrap(),
        0,
        "another project's revision of the same id is its own"
    );
    assert_eq!(store.given(&shop, &one).await.unwrap(), Some(1));
}

#[macro_export]
macro_rules! app_key_store_contract {
    (async $make:expr, $run:path) => {
        mod app_key_store_contract {
            #[allow(unused_imports)]
            use super::*;
            $crate::__contract_cases!(app_key_store; async $make, $run;
                a_project_never_rotated_holds_generation_zero,
                each_rotation_moves_the_generation_on_and_says_who_rotated_it_last,
                a_revision_keeps_the_first_generation_it_was_given);
        }
    };
    ($make:expr) => {
        mod app_key_store_contract {
            #[allow(unused_imports)]
            use super::*;
            $crate::__contract_cases!(app_key_store; sync $make;
                a_project_never_rotated_holds_generation_zero,
                each_rotation_moves_the_generation_on_and_says_who_rotated_it_last,
                a_revision_keeps_the_first_generation_it_was_given);
        }
    };
}
