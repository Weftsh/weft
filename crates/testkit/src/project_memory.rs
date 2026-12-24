//! The memory a project's production and its previews get (decision 0257), in the `ProjectStore` contract.

use weft_domain::{MemoryFigure, MemoryFigures, Project, ProjectId};
use weft_ports::ProjectStore;

use crate::project_settings::with_memory;
use crate::project_store::project;

fn figure(text: &str) -> MemoryFigure {
    MemoryFigure::parse(text).unwrap()
}

async fn kept(store: &impl ProjectStore, project: &Project) -> MemoryFigures {
    let by_id = store.by_id(&project.id).await.unwrap().unwrap().memory;
    let listed = store.list(&project.team).await.unwrap();
    assert_eq!(
        listed.iter().find(|p| p.id == project.id).unwrap().memory,
        by_id,
        "read alike however it is read"
    );
    by_id
}

/// A project keeps a figure for its production and one for its previews: each is set without the other, and cleared.
pub async fn keeps_the_memory_a_projects_apps_get(store: &impl ProjectStore) {
    let mut shop = project("prj_1", "team_a", "shop");
    shop.memory.production = figure("65536");
    store.create(shop.clone()).await.unwrap();
    store.create(project("prj_2", "team_a", "blog")).await.unwrap();
    assert_eq!(kept(store, &shop).await, shop.memory, "kept as created");

    let default = MemoryFigure::DEFAULT;
    for (previews, production) in [
        (figure("128"), figure("65536")),
        (figure("128"), figure("2048")),
        (default, figure("2048")),
        (figure("300"), default),
        (default, default),
    ] {
        let memory = MemoryFigures { previews, production };
        assert!(with_memory(store, &shop.id, memory).await.unwrap());
        assert_eq!(kept(store, &shop).await, memory);
    }
    let shop = store.by_id(&shop.id).await.unwrap().unwrap();
    assert_eq!(shop, project("prj_1", "team_a", "shop"), "and nothing else changed");
    let blog = store.by_id(&ProjectId::parse("prj_2").unwrap()).await.unwrap().unwrap();
    assert_eq!(blog, project("prj_2", "team_a", "blog"), "nor another project");
    assert!(!with_memory(store, &ProjectId::parse("prj_9").unwrap(), shop.memory).await.unwrap());
}

/// The figures go with the project as `delete` deletes it: one made again by its name, and even by its id, has none.
pub async fn forgets_the_memory_of_a_deleted_project(
    store: &impl ProjectStore,
    delete: impl AsyncFnOnce(&Project),
) {
    let shop = project("prj_1", "team_a", "shop");
    store.create(shop.clone()).await.unwrap();
    let memory = MemoryFigures { previews: figure("128"), production: figure("2048") };
    assert!(with_memory(store, &shop.id, memory).await.unwrap());
    delete(&shop).await;
    assert_eq!(store.by_id(&shop.id).await.unwrap(), None);
    store.create(shop.clone()).await.unwrap();
    assert_eq!(kept(store, &shop).await, MemoryFigures::default());
}
