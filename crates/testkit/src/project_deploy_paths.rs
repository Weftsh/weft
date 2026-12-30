//! The files and folders a push has to change to deploy a project (decision 2505), in the `ProjectStore` contract.

use weft_domain::{DeployPaths, Project, ProjectId};
use weft_ports::ProjectStore;

use crate::project_store::project;

/// The project as every read has it.
async fn kept(store: &impl ProjectStore, project: &Project) -> Project {
    let by_id = store.by_id(&project.id).await.unwrap().unwrap();
    assert_eq!(store.find(&project.team, &project.name).await.unwrap().as_ref(), Some(&by_id));
    assert!(store.list(&project.team).await.unwrap().contains(&by_id), "listed alike");
    assert!(store.with_repo(&project.repo).await.unwrap().contains(&by_id), "and by its repository");
    by_id
}

pub async fn keeps_a_projects_deploy_paths(store: &impl ProjectStore) {
    let paths = |text: &str| DeployPaths::parse(text).unwrap();
    let new = project("prj_1", "team_a", "shop");
    assert!(new.deploy_paths.is_empty());
    let shop = Project { deploy_paths: paths("web, package.json"), ..new.clone() };
    let blog = project("prj_2", "team_a", "blog");
    store.create(shop.clone()).await.unwrap();
    store.create(blog.clone()).await.unwrap();
    assert_eq!(kept(store, &shop).await, shop, "kept as created");
    for list in ["services/webhooks/**, app/[slug], !**/*.md", "b, a", "it's \"mine\", été", ""] {
        let now = Project { deploy_paths: paths(list), ..new.clone() };
        assert!(store.set_deploy_paths(&shop.id, &now.deploy_paths).await.unwrap());
        assert_eq!(kept(store, &shop).await, now, "in place of what it had, and nothing else changed");
    }
    assert_eq!(kept(store, &blog).await, blog, "nor another project");
    assert!(!store.set_deploy_paths(&ProjectId::parse("prj_9").unwrap(), &paths("web")).await.unwrap());
}
