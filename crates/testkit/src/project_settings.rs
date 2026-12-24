//! `ProjectStore::change_settings`, in its contract: each change is made to what stands.

use weft_domain::{AccessPolicy, FreezeAfter, FreezePolicy, Grantee, MemoryFigures, ProjectId};
use weft_ports::{ProjectStore, ProjectStoreError, Settings};

use crate::project_store::project;

/// Puts `policy` in place of who may open the project; whether there is one.
pub async fn with_access(
    store: &impl ProjectStore,
    project: &ProjectId,
    policy: &AccessPolicy,
) -> Result<bool, ProjectStoreError> {
    with(store, project, |settings| settings.access = policy.clone()).await
}

pub(crate) async fn with_freeze(
    store: &impl ProjectStore,
    project: &ProjectId,
    freeze: FreezePolicy,
) -> Result<bool, ProjectStoreError> {
    with(store, project, |settings| settings.freeze = freeze).await
}

pub(crate) async fn with_memory(
    store: &impl ProjectStore,
    project: &ProjectId,
    memory: MemoryFigures,
) -> Result<bool, ProjectStoreError> {
    with(store, project, |settings| settings.memory = memory).await
}

pub(crate) async fn with_build(
    store: &impl ProjectStore,
    project: &ProjectId,
    build: &weft_domain::ProjectBuild,
) -> Result<bool, ProjectStoreError> {
    with(store, project, |settings| settings.build = build.clone()).await
}

async fn with(
    store: &impl ProjectStore,
    project: &ProjectId,
    make: impl Fn(&mut Settings) + Send + Sync,
) -> Result<bool, ProjectStoreError> {
    let mut change = |settings: &mut Settings| {
        make(settings);
        true
    };
    Ok(store.change_settings(project, &mut change).await?.is_some())
}

/// Each change is handed what stands as it is made, and one that says so changes nothing.
pub async fn makes_each_change_to_the_settings_that_stand(store: &impl ProjectStore) {
    let shop = project("prj_1", "team_a", "shop");
    store.create(shop.clone()).await.unwrap();
    let user = |login: &str| Grantee::User(login.to_owned());
    for login in ["ann", "bob"] {
        assert!(
            with(store, &shop.id, |settings| {
                settings.access.allow(&user(login));
            })
            .await
            .unwrap()
        );
    }
    assert!(with(store, &shop.id, |settings| settings.freeze.previews = FreezeAfter::Never).await.unwrap());
    let mut refused = |settings: &mut Settings| {
        assert!(settings.access.grantees().contains(&user("ann")), "it is handed what stands");
        settings.access = AccessPolicy::default();
        false
    };
    let left = store.change_settings(&shop.id, &mut refused).await.unwrap().unwrap();
    assert_eq!(left, store.by_id(&shop.id).await.unwrap().unwrap(), "answered as it is kept");
    let named: Vec<Grantee> = left.access.grantees();
    assert!(named.contains(&user("ann")) && named.contains(&user("bob")), "{named:?}");
    assert_eq!(left.freeze.previews, FreezeAfter::Never);
    let mut never = |_: &mut Settings| panic!("there is nothing to change");
    let nobody = store.change_settings(&ProjectId::parse("prj_9").unwrap(), &mut never).await.unwrap();
    assert_eq!(nobody, None);
}
