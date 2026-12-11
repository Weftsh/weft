//! Share links on Postgres, revoked from many connections at once (decision 0186).

use weft_domain::{ProjectId, Timestamp};
use weft_ports::ShareLinkStore;

use super::{fresh, run};

/// Of many revocations of one link asked at once, by different people, one stands: every caller reads back that
/// revocation, and the link keeps it.
#[test]
fn keeps_one_revocation_of_many_asked_at_once() {
    run(async {
        let (stores, ()) = fresh().await;
        let project = ProjectId::parse("prj_shop").unwrap();
        let link = weft_testkit::share_link_store::link("shl_a", 1, 1_000_000);
        stores.add(&project, link).await.unwrap();
        // Every task started before any is awaited, so they race (a lazy `map` awaited in turn would not).
        let tasks: Vec<_> = (0..16u64)
            .map(|n| {
                let (stores, project) = (stores.clone(), project.clone());
                tokio::spawn(async move {
                    let by = format!("person {n}");
                    stores.revoke(&project, "shl_a", &by, Timestamp::from_millis(10 + n)).await.unwrap()
                })
            })
            .collect();
        let mut read_back = Vec::new();
        for task in tasks {
            read_back.push(task.await.unwrap().expect("the link").revoked.expect("revoked"));
        }
        let listed = stores.list(&project, Timestamp::from_millis(0)).await.unwrap();
        let kept = listed.first().and_then(|link| link.revoked.clone()).expect("the link, revoked");
        assert!(
            read_back.iter().all(|revocation| *revocation == kept),
            "every caller reads back the revocation kept, {kept:?}: {read_back:?}"
        );
    });
}
