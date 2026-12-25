//! The part of the `DeploymentStore` contract about deployments named with their projects, many at once:
//! `weft_testkit::named_deployments_contract!((store, guard))`.

use weft_domain::{ProductionAlias, RevisionStatus};
use weft_ports::{DeploymentStore, Named};

use crate::deployment_store::{project, rev, revision};

/// Each as `revision` and `alias` answer for it alone, whichever of its project's it is.
pub async fn reads_the_deployments_named_with_their_projects_aliases(store: &impl DeploymentStore) {
    let ready = RevisionStatus::Ready;
    let made =
        [("rev_1", "prj_a"), ("rev_2", "prj_a"), ("rev_3", "prj_a"), ("rev_4", "prj_b"), ("rev_5", "prj_c")];
    for (id, of) in made {
        store.add_revision(revision(id, of, ready, 1)).await.unwrap();
    }
    let mut serves = ProductionAlias::default();
    for id in ["rev_1", "rev_2"] {
        serves.promote(&rev(id), ready, serves.version()).unwrap();
    }
    serves.rollback(serves.version()).unwrap();
    store.save_alias(&project("prj_a"), &serves, 0).await.unwrap();

    let pair = |(id, of): (&str, &str)| (project(of), rev(id));
    let named = [made[0], made[1], made[3], ("rev_5", "prj_a"), ("rev_9", "prj_a"), ("rev_1", "prj_z")];
    let read = store.named(&named.map(pair).into()).await.unwrap();
    let mut expected = Named::new();
    for (id, of) in [made[0], made[1], made[3]] {
        let alias = if of == "prj_a" { serves.clone() } else { ProductionAlias::default() };
        expected.insert(pair((id, of)), (revision(id, of, ready, 1), alias));
    }
    assert_eq!(read, expected, "one that is not of the project it is named with is not there");
    assert_eq!(store.named(&[].into()).await.unwrap(), Named::new());
}

#[macro_export]
macro_rules! named_deployments_contract {
    (async $make:expr, $run:path) => {
        mod named_deployments_contract {
            #[allow(unused_imports)]
            use super::*;
            $crate::__contract_cases!(deployment_store_named; async $make, $run;
                reads_the_deployments_named_with_their_projects_aliases);
        }
    };
    ($make:expr) => {
        mod named_deployments_contract {
            #[allow(unused_imports)]
            use super::*;
            $crate::__contract_cases!(deployment_store_named; sync $make;
                reads_the_deployments_named_with_their_projects_aliases);
        }
    };
}
