//! How many times its project had been stopped, in the `DeploymentStore` contract.

use weft_domain::{ProductionAlias, Revision, RevisionStatus};
use weft_ports::DeploymentStore;

use crate::deployment_store::{project, rev, revision};

/// Each read of a deployment is a statement of its own, so each is asked.
pub async fn keeps_how_many_stops_its_project_had(store: &impl DeploymentStore) {
    let shop = project("prj_a");
    let made = [("rev_1", 0), ("rev_2", 3)]
        .map(|(id, stops)| Revision { stops, ..revision(id, "prj_a", RevisionStatus::Ready, 1) });
    for one in &made {
        store.add_revision(one.clone()).await.unwrap();
        assert_eq!(store.revision(&shop, &one.id).await.unwrap().as_ref(), Some(one));
    }
    let mut alias = ProductionAlias::default();
    alias.promote(&rev("rev_1"), RevisionStatus::Ready, 0).unwrap();
    store.save_alias(&shop, &alias, 0).await.unwrap();
    let [first, second] = made;
    let newest_first = [second.clone(), first.clone()];
    assert_eq!(store.revisions(&shop).await.unwrap(), newest_first);
    assert_eq!(store.history(&shop).await.unwrap().1, newest_first);
    let stands = store.standing(std::slice::from_ref(&shop)).await.unwrap().remove(0);
    assert_eq!((stands.newest, stands.production), (Some(second.clone()), Some(first)));
    assert_eq!(store.routed(&[shop]).await.unwrap().remove(0).ready, [second]);
}
