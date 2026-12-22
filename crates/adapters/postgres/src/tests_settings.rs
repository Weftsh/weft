//! A project's settings changed by many requests at once.

use super::{fresh, run};

/// Real concurrency: ten people each given a preview at the same moment are all let in. Each change was made to what its
/// request had read before it, so the last one written undid the others: two people taken off at once left one on.
#[test]
fn keeps_every_change_to_who_may_open_a_project_when_many_are_made_at_once() {
    run(async {
        let (stores, ()) = fresh().await;
        let project = weft_testkit::project_store::project("prj_a", "team_1", "shop");
        weft_ports::ProjectStore::create(&stores, project.clone()).await.unwrap();
        let project = project.id;
        let changes = (0..10).map(|n| {
            let (stores, project) = (stores.clone(), project.clone());
            tokio::spawn(async move {
                let grantee = weft_domain::Grantee::User(format!("person-{n}"));
                let mut allow = |settings: &mut weft_ports::Settings| settings.access.allow(&grantee);
                weft_ports::ProjectStore::change_settings(&stores, &project, &mut allow).await.unwrap();
            })
        });
        let changes: Vec<_> = changes.collect();
        for change in changes {
            change.await.unwrap();
        }
        let kept = weft_ports::ProjectStore::by_id(&stores, &project).await.unwrap().unwrap();
        assert_eq!(kept.access.github_users.len(), 10);
    });
}
