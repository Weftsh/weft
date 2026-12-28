//! What a team may add, a day's allowance and the servers it holds without a plan, taken from many connections at once
//! on Postgres.

use weft_domain::allowance::Added;
use weft_domain::{
    CloudAccount, CloudKind, CloudServer, NeedsPlan, ScalingMode, ServerCap, ServerConnection, ServerId,
    SshTarget, TeamId, Timestamp,
};
use weft_ports::{AllowanceStore, CloudStore, Reserved, ServerStore, Took};

use super::{fresh, run};

#[test]
fn takes_at_once_never_pass_the_allowance() {
    run(async {
        let (stores, ()) = fresh().await;
        let team = TeamId::parse("team_a").unwrap();
        let now = Timestamp::from_millis(400 * 24 * 3_600_000);
        // Every task started before any is awaited, so they race (a lazy `map` awaited in turn would not).
        let tasks: Vec<_> = (0..24)
            .map(|n| {
                let (stores, team) = (stores.clone(), team.clone());
                tokio::spawn(
                    async move { stores.take(&team, Added::Project, 3, now, &format!("alw_{n}")).await },
                )
            })
            .collect();
        let mut slots = 0;
        for task in tasks {
            if task.await.unwrap().unwrap() == Took::Slot {
                slots += 1;
            }
        }
        assert_eq!(slots, 3, "of 24 takes at once, exactly the allowance find a slot");
    });
}

/// A person connecting servers over SSH and making them in a cloud at once, from as many tabs as they like.
#[test]
fn servers_added_at_once_never_pass_what_a_team_holds_without_a_plan() {
    run(async {
        let (stores, ()) = fresh().await;
        let team = TeamId::parse("team_a").unwrap();
        let account = CloudAccount {
            team: team.clone(),
            kind: CloudKind::Hetzner,
            region: "fsn1".to_owned(),
            max_servers: 40,
            scaling: ScalingMode::On,
            sealed_token: vec![1],
            created_at: Timestamp::from_millis(5),
            price: None,
            size: None,
        };
        CloudStore::connect(&stores, account.clone()).await.unwrap();
        let cap = Some(ServerCap { most: 2, why: NeedsPlan::ThirdServer });
        let tasks: Vec<_> = (0..24)
            .map(|n| {
                let (stores, team, at) = (stores.clone(), team.clone(), Timestamp::from_millis(6));
                let account = account.clone();
                let id = ServerId::parse(&format!("srv_{n}")).unwrap();
                tokio::spawn(async move {
                    if n % 2 == 0 {
                        let kind = CloudKind::Hetzner;
                        let (machine, region) = (None, "fsn1".to_owned());
                        let (size, price) = (None, None);
                        let server =
                            CloudServer { id, team, kind, machine, region, created_at: at, size, price };
                        return stores.reserve(&account, server, cap).await.unwrap() == Reserved::Kept;
                    }
                    let target = SshTarget::parse("203.0.113.9", None, None).unwrap();
                    let (key, host_key, keep_key, key_mark) = (None, None, true, 0);
                    let server = ServerConnection {
                        id,
                        team,
                        target,
                        key,
                        host_key,
                        keep_key,
                        key_mark,
                        created_at: at,
                    };
                    ServerStore::connect(&stores, server, cap).await.unwrap().is_ok()
                })
            })
            .collect();
        let mut kept = 0;
        for task in tasks {
            kept += usize::from(task.await.unwrap());
        }
        assert_eq!(kept, 2, "of 24 added at once, exactly the two a team holds without a card");
        let connected = stores.connections(&team).await.unwrap().len();
        assert_eq!(connected + stores.servers(&team).await.unwrap().len(), 2);
    });
}
