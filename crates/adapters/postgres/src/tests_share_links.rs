//! Share links and bypass tokens on Postgres, made and revoked from many connections at once (decisions 0186 and 0009).

use weft_domain::{ProjectId, Timestamp, TokenScope};
use weft_ports::{BypassStore, ShareLinkStore};

use super::{fresh, run};

/// Of many revocations of one link asked at once, by different people, one stands: every caller reads back that
/// revocation, and the link keeps it.
#[test]
fn keeps_one_revocation_of_many_asked_at_once() {
    run(async {
        let (stores, ()) = fresh().await;
        let project = ProjectId::parse("prj_shop").unwrap();
        let link = weft_testkit::share_link_store::link("shl_a", 1, 1_000_000);
        ShareLinkStore::add(&stores, &project, link, (10, Timestamp::from_millis(0))).await.unwrap();
        // Every task started before any is awaited, so they race (a lazy `map` awaited in turn would not).
        let tasks: Vec<_> = (0..16u64)
            .map(|n| {
                let (stores, project) = (stores.clone(), project.clone());
                tokio::spawn(async move {
                    let by = format!("person {n}");
                    ShareLinkStore::revoke(&stores, &project, "shl_a", &by, Timestamp::from_millis(10 + n))
                        .await
                        .unwrap()
                })
            })
            .collect();
        let mut read_back = Vec::new();
        for task in tasks {
            read_back.push(task.await.unwrap().expect("the link").revoked.expect("revoked"));
        }
        let listed = ShareLinkStore::list(&stores, &project, Timestamp::from_millis(0)).await.unwrap();
        let kept = listed.first().and_then(|link| link.revoked.clone()).expect("the link, revoked");
        assert!(
            read_back.iter().all(|revocation| *revocation == kept),
            "every caller reads back the revocation kept, {kept:?}: {read_back:?}"
        );
    });
}

/// A count that is not one step with its write lets every one of these see room for itself.
#[test]
fn makes_no_more_bypass_tokens_or_share_links_at_once_than_a_project_may_have() {
    run(async {
        let (stores, ()) = fresh().await;
        let project = ProjectId::parse("prj_shop").unwrap();
        let tasks: Vec<_> = (0..16u64)
            .map(|n| {
                let (stores, project) = (stores.clone(), project.clone());
                tokio::spawn(async move {
                    let token =
                        weft_testkit::bypass_store::token(&format!("byp_{n}"), TokenScope::Previews, n);
                    let link = weft_testkit::share_link_store::link(&format!("shl_{n}"), 1, 100);
                    let most = (3, Timestamp::from_millis(0));
                    tokio::join!(
                        BypassStore::add(&stores, &project, token, 3),
                        ShareLinkStore::add(&stores, &project, link, most)
                    )
                })
            })
            .collect();
        let (mut tokens, mut links) = (0, 0);
        for task in tasks {
            let (token, link) = task.await.unwrap();
            tokens += usize::from(token.is_ok());
            links += usize::from(link.is_ok());
        }
        assert_eq!((tokens, links), (3, 3), "of 16 of each at once, exactly as many as fit");
        assert_eq!(BypassStore::list(&stores, &project).await.unwrap().len(), 3);
    });
}
