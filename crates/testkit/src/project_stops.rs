//! That a team stopped a project, in the `ProjectStore` contract. Nothing in the port writes a stop: here a project is
//! created stopped.

use std::collections::BTreeSet;

use weft_domain::{Project, ProjectId, RevisionId, ServerId, Stop, Timestamp};
use weft_ports::ProjectStore;

use crate::project_store::project;

fn servers(ids: &[&str]) -> BTreeSet<ServerId> {
    ids.iter().map(|id| ServerId::parse(id).unwrap()).collect()
}

fn revision(id: &str) -> RevisionId {
    RevisionId::parse(id).unwrap()
}

/// `prj_1`, stopped for the second time, and two servers have not answered.
pub fn stopped_project() -> Project {
    let stop = Stop {
        number: 2,
        by: "octocat".to_owned(),
        at: Timestamp::from_millis(5),
        starts_with: None,
        waits: servers(&["srv_a", "srv_b"]),
    };
    Project { stops: stop.number, stopped: Some(stop), ..project("prj_1", "team_a", "shop") }
}

/// The stop of `project`, which reads alike however it is read, as does how many there were: as many as it had, for no
/// step of the port stops it again.
async fn kept(store: &impl ProjectStore, project: &Project) -> Option<Stop> {
    let by_id = store.by_id(&project.id).await.unwrap().unwrap();
    assert!(store.list(&project.team).await.unwrap().contains(&by_id));
    assert_eq!(store.find(&project.team, &project.name).await.unwrap().as_ref(), Some(&by_id));
    assert_eq!(by_id.stops, project.stops, "also once it is started");
    by_id.stopped
}

pub async fn keeps_that_a_project_is_stopped(store: &impl ProjectStore) {
    let mut shop = stopped_project();
    shop.stopped.as_mut().unwrap().starts_with = Some(revision("rev_1"));
    store.create(shop.clone()).await.unwrap();
    assert_eq!(kept(store, &shop).await, shop.stopped);
    let blog = project("prj_2", "team_a", "blog");
    store.create(blog.clone()).await.unwrap();
    assert_eq!(kept(store, &blog).await, None, "a new project is not stopped");
}

pub async fn starts_a_stopped_project_and_no_other(store: &impl ProjectStore) {
    let shop = stopped_project();
    let blog =
        Project { stopped: shop.stopped.clone(), stops: shop.stops, ..project("prj_2", "team_a", "blog") };
    store.create(shop.clone()).await.unwrap();
    store.create(blog.clone()).await.unwrap();
    assert!(store.start(&shop.id).await.unwrap());
    assert_eq!(kept(store, &shop).await, None);
    assert!(!store.start(&shop.id).await.unwrap(), "it runs already");
    assert_eq!(kept(store, &blog).await, blog.stopped);
    assert!(!store.start(&ProjectId::parse("prj_9").unwrap()).await.unwrap());
}

pub async fn changes_no_stop_of_a_project_that_runs(store: &impl ProjectStore) {
    let blog = project("prj_1", "team_a", "blog");
    store.create(blog.clone()).await.unwrap();
    let (deploy, server) = (revision("rev_1"), ServerId::parse("srv_a").unwrap());
    assert_eq!(store.starts_with(&blog.id, &deploy, 0, None).await, Ok(false));
    assert_eq!(store.started_by(&blog.id, &deploy).await, Ok(false));
    assert_eq!(store.ended_on(&blog.id, &server, 0).await, Ok(false));
    assert_eq!(kept(store, &blog).await, None);
}

/// `deploy` is not noted by a request that read another stop than the one that stands, or another deploy as noted.
async fn notes_nothing(
    store: &impl ProjectStore,
    project: &Project,
    deploy: &RevisionId,
    read: &[(u64, Option<&RevisionId>)],
) {
    let before = kept(store, project).await;
    for (number, over) in read {
        let noted = store.starts_with(&project.id, deploy, *number, *over).await;
        assert_eq!(noted, Ok(false), "asked for at stop {number}, over {over:?}");
        assert_eq!(kept(store, project).await, before, "asked for at stop {number}, over {over:?}");
    }
}

pub async fn is_started_only_by_the_deploy_noted_last(store: &impl ProjectStore) {
    let shop = stopped_project();
    store.create(shop.clone()).await.unwrap();
    let (first, second) = (revision("rev_1"), revision("rev_2"));
    notes_nothing(store, &shop, &first, &[(1, None), (3, None), (u64::MAX, None), (2, Some(&second))]).await;
    let said = [
        store.started_by(&shop.id, &first).await,
        store.starts_with(&shop.id, &first, 2, None).await,
        store.starts_with(&shop.id, &first, 2, Some(&first)).await,
        store.starts_with(&shop.id, &second, 2, Some(&first)).await,
        store.started_by(&shop.id, &first).await,
    ];
    let expected = [Ok(false), Ok(true), Ok(false), Ok(true), Ok(false)];
    assert_eq!(said, expected, "none was noted, noted, noted already, another noted, no longer the one");
    let noted = Stop { starts_with: Some(second.clone()), ..shop.stopped.clone().unwrap() };
    assert_eq!(kept(store, &shop).await, Some(noted), "and the rest of the stop is as it was");
    let (third, over) = (revision("rev_3"), Some(&second));
    let late = [(1, over), (3, over), (u64::MAX, over), (2, None), (2, Some(&first)), (2, Some(&third))];
    notes_nothing(store, &shop, &third, &late).await;
    assert!(store.started_by(&shop.id, &second).await.unwrap());
    assert_eq!(kept(store, &shop).await, None);
    assert!(!store.started_by(&shop.id, &second).await.unwrap());
}

pub async fn waits_for_each_server_until_it_answers_this_stop(store: &impl ProjectStore) {
    let shop = stopped_project();
    store.create(shop.clone()).await.unwrap();
    let [a, b, other] = ["srv_a", "srv_b", "srv_c"].map(|id| ServerId::parse(id).unwrap());
    for (server, number) in [(&a, 1), (&a, 3), (&a, u64::MAX), (&other, 2)] {
        assert!(!store.ended_on(&shop.id, server, number).await.unwrap(), "{server} of stop {number}");
    }
    assert_eq!(kept(store, &shop).await, shop.stopped);

    let both = [&a, &b].map(|server| store.ended_on(&shop.id, server, 2));
    assert_eq!(crate::all_at_once(both.into()).await, [Ok(true), Ok(true)], "neither undoes the other");
    let ended = Stop { waits: servers(&[]), ..shop.stopped.clone().unwrap() };
    assert_eq!(kept(store, &shop).await, Some(ended), "it is still stopped, and nothing of it runs");
    assert!(!store.ended_on(&shop.id, &a, 2).await.unwrap(), "it said so already");
}
