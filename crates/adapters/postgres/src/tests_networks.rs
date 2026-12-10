//! A team's networks on Postgres, changed from many connections at once.

use std::collections::BTreeSet;

use weft_domain::network::{Network, NetworkChange, NetworkName};
use weft_domain::{ProjectId, TeamId};
use weft_ports::NetworkStore;

use super::{fresh, run};

#[test]
fn changes_at_once_all_land() {
    run(async {
        let (stores, ()) = fresh().await;
        let team = TeamId::parse("team_a").unwrap();
        let shop = NetworkName::parse("shop").unwrap();
        stores.create(Network::new(team.clone(), shop.clone())).await.unwrap();
        // Every task started before any is awaited, so they race (a lazy `map` awaited in turn would not).
        let tasks: Vec<_> = (0..16)
            .map(|n| {
                let (stores, team, shop) = (stores.clone(), team.clone(), shop.clone());
                tokio::spawn(async move {
                    let project = ProjectId::parse(&format!("prj_{n}")).unwrap();
                    stores.change(&team, &shop, NetworkChange::Add(BTreeSet::from([project]))).await
                })
            })
            .collect();
        for task in tasks {
            task.await.unwrap().unwrap();
        }
        let held = stores.find(&team, &shop).await.unwrap().unwrap().projects;
        assert_eq!(held.len(), 16, "each of 16 adds at once kept, none written over by another");
    });
}

#[test]
fn creates_at_once_never_pass_the_limit() {
    run(async {
        let (stores, ()) = fresh().await;
        let team = TeamId::parse("team_a").unwrap();
        let tasks: Vec<_> = (0..weft_domain::network::MAX_NETWORKS + 10)
            .map(|n| {
                let (stores, team) = (stores.clone(), team.clone());
                tokio::spawn(async move {
                    stores.create(Network::new(team, NetworkName::parse(&format!("net-{n}")).unwrap())).await
                })
            })
            .collect();
        let mut made = 0;
        for task in tasks {
            if task.await.unwrap().is_ok() {
                made += 1;
            }
        }
        assert_eq!(made, weft_domain::network::MAX_NETWORKS, "exactly the limit, however many at once");
    });
}
