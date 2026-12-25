//! The `EnvStore` contract: `weft_testkit::env_store_contract!((store, guard))`.

use weft_domain::{EnvName, EnvTarget, ProjectId, Timestamp};
use weft_ports::{EnvStore, StoredEnv};

fn project(id: &str) -> ProjectId {
    ProjectId::parse(id).unwrap()
}

pub fn stored(name: &str, target: EnvTarget, sealed: &[u8], at: u64) -> StoredEnv {
    StoredEnv {
        name: EnvName::parse(name).unwrap(),
        target,
        sealed: sealed.to_vec(),
        write_only: false,
        service: None,
        updated_at: Timestamp::from_millis(at),
    }
}

fn summary(values: &[StoredEnv]) -> Vec<(String, EnvTarget, Vec<u8>)> {
    values.iter().map(|v| (v.name.to_string(), v.target, v.sealed.clone())).collect()
}

/// Sorted by name in byte order (`API_URL` before `A_FIRST`, as `P` comes before `_`), whatever a
/// database's collation would say, then production before preview.
pub async fn keeps_a_value_per_name_and_environment(store: &impl EnvStore) {
    let shop = project("prj_shop");
    store.set(&shop, stored("API_URL", EnvTarget::Preview, b"staging", 1)).await.unwrap();
    store.set(&shop, stored("API_URL", EnvTarget::Production, b"live", 2)).await.unwrap();
    store.set(&shop, stored("A_FIRST", EnvTarget::Preview, b"a", 3)).await.unwrap();
    store.set(&shop, stored("api_url", EnvTarget::Preview, b"lower", 4)).await.unwrap();
    assert_eq!(
        summary(&store.list(&shop).await.unwrap()),
        [
            ("API_URL".to_owned(), EnvTarget::Production, b"live".to_vec()),
            ("API_URL".to_owned(), EnvTarget::Preview, b"staging".to_vec()),
            ("A_FIRST".to_owned(), EnvTarget::Preview, b"a".to_vec()),
            ("api_url".to_owned(), EnvTarget::Preview, b"lower".to_vec()),
        ]
    );
    let write_only = StoredEnv { write_only: true, ..stored("A_FIRST", EnvTarget::Preview, b"b", 5) };
    store.set(&shop, write_only).await.unwrap();
    let named = store.names(&shop).await.unwrap().into_iter();
    let named = named.map(|v| (v.name.to_string(), v.target, v.write_only, v.updated_at.as_millis()));
    let listed = store.list(&shop).await.unwrap().into_iter();
    let listed = listed.map(|v| (v.name.to_string(), v.target, v.write_only, v.updated_at.as_millis()));
    assert_eq!(named.collect::<Vec<_>>(), listed.collect::<Vec<_>>());
    assert!(store.names(&project("prj_other")).await.unwrap().is_empty());
}

pub async fn replaces_the_value_an_environment_had(store: &impl EnvStore) {
    let shop = project("prj_shop");
    store.set(&shop, stored("KEY", EnvTarget::Production, b"old", 1)).await.unwrap();
    store.set(&shop, stored("KEY", EnvTarget::Production, b"new", 5)).await.unwrap();
    let values = store.list(&shop).await.unwrap();
    assert_eq!(summary(&values), [("KEY".to_owned(), EnvTarget::Production, b"new".to_vec())]);
    assert_eq!(values[0].updated_at.as_millis(), 5);
}

pub async fn unsets_a_name_from_every_environment(store: &impl EnvStore) {
    let shop = project("prj_shop");
    store.set(&shop, stored("KEY", EnvTarget::Production, b"p", 1)).await.unwrap();
    store.set(&shop, stored("KEY", EnvTarget::Preview, b"v", 1)).await.unwrap();
    store.set(&shop, stored("OTHER", EnvTarget::Preview, b"o", 1)).await.unwrap();
    let key = EnvName::parse("KEY").unwrap();
    assert!(store.unset(&shop, &key).await.unwrap());
    assert!(!store.unset(&shop, &key).await.unwrap());
    assert_eq!(
        summary(&store.list(&shop).await.unwrap()),
        [("OTHER".to_owned(), EnvTarget::Preview, b"o".to_vec())]
    );
}

pub async fn unsets_a_name_from_one_environment_only(store: &impl EnvStore) {
    let shop = project("prj_shop");
    store.set(&shop, stored("KEY", EnvTarget::Production, b"p", 1)).await.unwrap();
    store.set(&shop, stored("KEY", EnvTarget::Preview, b"v", 1)).await.unwrap();
    let key = EnvName::parse("KEY").unwrap();
    assert!(!store.unset_target(&project("prj_other"), &key, EnvTarget::Production).await.unwrap());
    assert!(store.unset_target(&shop, &key, EnvTarget::Production).await.unwrap());
    assert!(!store.unset_target(&shop, &key, EnvTarget::Production).await.unwrap());
    assert_eq!(
        summary(&store.list(&shop).await.unwrap()),
        [("KEY".to_owned(), EnvTarget::Preview, b"v".to_vec())]
    );
}

pub async fn keeps_projects_apart(store: &impl EnvStore) {
    store.set(&project("prj_a"), stored("KEY", EnvTarget::Production, b"a", 1)).await.unwrap();
    store.set(&project("prj_b"), stored("KEY", EnvTarget::Production, b"b", 1)).await.unwrap();
    store.unset(&project("prj_b"), &EnvName::parse("KEY").unwrap()).await.unwrap();
    assert_eq!(summary(&store.list(&project("prj_a")).await.unwrap()).len(), 1);
    assert!(store.list(&project("prj_b")).await.unwrap().is_empty());
}

#[macro_export]
macro_rules! env_store_contract {
    (async $make:expr, $run:path) => {
        mod env_store_contract {
            #[allow(unused_imports)]
            use super::*;
            $crate::__contract_cases!(env_store; async $make, $run; keeps_a_value_per_name_and_environment,
                replaces_the_value_an_environment_had, unsets_a_name_from_every_environment,
                unsets_a_name_from_one_environment_only, keeps_projects_apart);
        }
    };
    ($make:expr) => {
        mod env_store_contract {
            #[allow(unused_imports)]
            use super::*;
            $crate::__contract_cases!(env_store; sync $make; keeps_a_value_per_name_and_environment,
                replaces_the_value_an_environment_had, unsets_a_name_from_every_environment,
                unsets_a_name_from_one_environment_only, keeps_projects_apart);
        }
    };
}
