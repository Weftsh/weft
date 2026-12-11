//! A server's install keys on Postgres, admitted and sealed from many connections at once.

use weft_domain::{ServerId, TeamId};
use weft_ports::{InstallAdmission, InstallKeyStore};

use super::{fresh, run};

#[test]
fn admits_and_seals_at_once_never_lose_the_newest_install() {
    run(async {
        let (stores, ()) = fresh().await;
        let team = TeamId::parse("team_a").unwrap();
        let servers: Vec<_> = (0..4).map(|n| ServerId::parse(&format!("srv_{n}")).unwrap()).collect();
        // Every task started before any is awaited, so they race (a lazy `map` awaited in turn would not). Every third
        // is a call with the server's own key; the rest are install keys stamped 1 to 47, newest last.
        let tasks: Vec<_> = (1..=48u64)
            .flat_map(|stamp| servers.iter().map(move |server| (stamp, server.clone())))
            .map(|(stamp, server)| {
                let (stores, team) = (stores.clone(), team.clone());
                tokio::spawn(async move {
                    if stamp % 3 == 0 {
                        stores.own_key_used(&server, &team).await.map(|_| ())
                    } else {
                        stores.admit(&server, &team, stamp).await.map(|_| ())
                    }
                })
            })
            .collect();
        for task in tasks {
            task.await.unwrap().unwrap();
        }
        for server in &servers {
            // Nothing seals past 47 until 47 is accepted, so it was; the own key then seals it, whatever the order.
            assert!(!stores.own_key_used(server, &team).await.unwrap());
            assert_eq!(
                stores.admit(server, &team, 47).await.unwrap(),
                InstallAdmission::Spent,
                "{server}: the newest install key accepted is the newest sealed"
            );
            assert_eq!(stores.admit(server, &team, 49).await.unwrap(), InstallAdmission::Accepted);
        }
    });
}
