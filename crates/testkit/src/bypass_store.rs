//! The `BypassStore` contract: `weft_testkit::bypass_store_contract!((store, guard))`.

use weft_domain::{BypassToken, ProjectId, Timestamp, TokenScope};
use weft_ports::BypassStore;

fn project(id: &str) -> ProjectId {
    ProjectId::parse(id).unwrap()
}

pub fn token(id: &str, scope: TokenScope, at: u64) -> BypassToken {
    BypassToken {
        id: id.to_owned(),
        digest: format!("digest-of-{id}"),
        scope,
        created_at: Timestamp::from_millis(at),
    }
}

pub async fn lists_tokens_oldest_first_and_every_project(store: &impl BypassStore) {
    store.add(&project("prj_shop"), token("byp_b", TokenScope::Previews, 2)).await.unwrap();
    store.add(&project("prj_shop"), token("byp_a", TokenScope::PreviewsAndProduction, 1)).await.unwrap();
    store.add(&project("prj_blog"), token("byp_c", TokenScope::Previews, 3)).await.unwrap();
    assert_eq!(
        store.list(&project("prj_shop")).await.unwrap(),
        [token("byp_a", TokenScope::PreviewsAndProduction, 1), token("byp_b", TokenScope::Previews, 2)]
    );
    let all = store.all().await.unwrap();
    assert_eq!(all.len(), 3);
    assert!(all.contains(&(project("prj_blog"), token("byp_c", TokenScope::Previews, 3))));
    let asked = [project("prj_shop"), project("prj_none")];
    let theirs: Vec<_> = all.into_iter().filter(|(project, _)| asked.contains(project)).collect();
    assert_eq!(
        store.of_projects(&asked).await.unwrap(),
        theirs,
        "a team's projects' own, as `all` lists them"
    );
    assert_eq!(theirs.len(), 2);
    assert_eq!(store.of_projects(&[]).await.unwrap(), []);
}

pub async fn revokes_only_the_projects_own_token(store: &impl BypassStore) {
    store.add(&project("prj_shop"), token("byp_a", TokenScope::Previews, 1)).await.unwrap();
    assert!(!store.revoke(&project("prj_blog"), "byp_a").await.unwrap());
    assert!(store.revoke(&project("prj_shop"), "byp_a").await.unwrap());
    assert!(!store.revoke(&project("prj_shop"), "byp_a").await.unwrap());
    assert!(store.all().await.unwrap().is_empty());
}

#[macro_export]
macro_rules! bypass_store_contract {
    (async $make:expr, $run:path) => {
        mod bypass_store_contract {
            #[allow(unused_imports)]
            use super::*;
            $crate::__contract_cases!(bypass_store; async $make, $run;
                lists_tokens_oldest_first_and_every_project, revokes_only_the_projects_own_token);
        }
    };
    ($make:expr) => {
        mod bypass_store_contract {
            #[allow(unused_imports)]
            use super::*;
            $crate::__contract_cases!(bypass_store; sync $make;
                lists_tokens_oldest_first_and_every_project, revokes_only_the_projects_own_token);
        }
    };
}
