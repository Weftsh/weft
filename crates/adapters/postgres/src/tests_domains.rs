//! Custom domains on Postgres, moved from many connections at once (decision 0182).

use weft_domain::{CustomDomain, ProjectId};
use weft_ports::DomainStore;

use super::{fresh, run};

/// Of twenty moves of one domain from its holder at once, one moves it: each is a compare-and-set on the holder.
#[test]
fn of_many_moves_from_one_holder_at_once_one_moves_the_domain() {
    run(async {
        let (stores, ()) = fresh().await;
        let www = CustomDomain::parse("www.shop.example", &[]).unwrap();
        let holder = ProjectId::parse("prj_shop").unwrap();
        stores.add(&holder, &www).await.unwrap();
        // Every task started before any is awaited, so they race (a lazy `map` awaited in turn would not).
        let tasks: Vec<_> = (0..20)
            .map(|n| {
                let (stores, www, holder) = (stores.clone(), www.clone(), holder.clone());
                tokio::spawn(async move {
                    let to = ProjectId::parse(&format!("prj_{n}")).unwrap();
                    stores.move_to(&www, &holder, &to).await.unwrap().then_some(to)
                })
            })
            .collect();
        let mut moved = Vec::new();
        for task in tasks {
            moved.extend(task.await.unwrap());
        }
        assert_eq!(moved.len(), 1, "{moved:?}");
        assert_eq!(stores.all().await.unwrap(), [(www, moved.remove(0))]);
    });
}
