//! A server's install keys and call key on Postgres, admitted, bound and sealed from many connections at once.

use weft_domain::{ServerId, TeamId};
use weft_ports::{InstallAdmission, InstallKeyStore, OwnAdmission};

use super::{fresh, run};

fn key(n: u64) -> String {
    format!("ed25519:{n:02x}")
}

#[test]
fn admits_binds_and_seals_at_once_never_lose_the_newest_install() {
    run(async {
        let (stores, ()) = fresh().await;
        let team = TeamId::parse("team_a").unwrap();
        let servers: Vec<_> = (0..4).map(|n| ServerId::parse(&format!("srv_{n}")).unwrap()).collect();
        // Every task started before any is awaited, so they race (a lazy `map` awaited in turn would not). Every third
        // is a call with the server's own key, signed with the key of the install before it; the rest are install
        // keys stamped 1 to 47, newest last, each signed with a key of its own.
        let tasks: Vec<_> = (1..=48u64)
            .flat_map(|stamp| servers.iter().map(move |server| (stamp, server.clone())))
            .map(|(stamp, server)| {
                let (stores, team) = (stores.clone(), team.clone());
                tokio::spawn(async move {
                    if stamp % 3 == 0 {
                        stores.own_key_used(&server, &team, Some(&key(stamp - 1)), None).await.map(|_| ())
                    } else {
                        stores.admit(&server, &team, stamp, &key(stamp), None).await.map(|_| ())
                    }
                })
            })
            .collect();
        for task in tasks {
            task.await.unwrap().unwrap();
        }
        for server in &servers {
            // Nothing binds past 47 until 47 is accepted, and nothing older binds once it is: its key is the one bound.
            let own = stores.own_key_used(server, &team, Some(&key(47)), None).await.unwrap();
            assert_eq!(own, OwnAdmission::Admitted, "{server}: the newest install's key is bound");
            assert_eq!(
                stores.admit(server, &team, 47, &key(47), None).await.unwrap(),
                InstallAdmission::Accepted
            );
            assert_eq!(
                stores.admit(server, &team, 46, &key(46), None).await.unwrap(),
                InstallAdmission::Spent
            );
            assert_eq!(
                stores.admit(server, &team, 49, &key(49), None).await.unwrap(),
                InstallAdmission::Accepted
            );
        }
    });
}

/// Of many keys presented at once to bind a server, by its own key with none bound or by one install's key, exactly
/// one binds: every other call is refused, then and after.
#[test]
fn binds_one_key_of_many_presented_at_once() {
    run(async {
        let (stores, ()) = fresh().await;
        let team = TeamId::parse("team_a").unwrap();
        let servers: Vec<_> = (0..8).map(|n| ServerId::parse(&format!("srv_{n}")).unwrap()).collect();
        let tasks: Vec<_> = servers
            .iter()
            .flat_map(|server| (1..=6u64).map(move |n| (server.clone(), n)))
            .map(|(server, n)| {
                let (stores, team) = (stores.clone(), team.clone());
                tokio::spawn(async move {
                    // Even servers bind by their own key, odd ones by an install key stamped 5.
                    let admitted = if server.as_str().ends_with(['0', '2', '4', '6']) {
                        stores.own_key_used(&server, &team, Some(&key(n)), None).await.unwrap()
                            == OwnAdmission::Admitted
                    } else {
                        stores.admit(&server, &team, 5, &key(n), None).await.unwrap()
                            == InstallAdmission::Accepted
                    };
                    (server, n, admitted)
                })
            })
            .collect();
        let mut admitted = Vec::new();
        for task in tasks {
            let (server, n, yes) = task.await.unwrap();
            if yes {
                admitted.push((server, n));
            }
        }
        for server in &servers {
            let winners: Vec<_> = admitted.iter().filter(|(s, _)| s == server).map(|(_, n)| *n).collect();
            assert_eq!(winners.len(), 1, "{server}: keys {winners:?} were all admitted");
            for n in 1..=6u64 {
                let again = stores.own_key_used(server, &team, Some(&key(n)), None).await.unwrap();
                let expected =
                    if winners.contains(&n) { OwnAdmission::Admitted } else { OwnAdmission::OtherKey };
                assert_eq!(again, expected, "{server}: key {n}");
            }
        }
    });
}

/// A server a control plane before call keys accepted an install key for (decision 0180) binds the key its agent then
/// signs with: for that install while its own key has not been used, else for the install its own key sealed.
#[test]
fn a_row_from_before_call_keys_binds_as_the_domain_says() {
    run(async {
        let (stores, ()) = fresh().await;
        let team = TeamId::parse("team_a").unwrap();
        let (accepted, sealed) = (ServerId::parse("srv_1").unwrap(), ServerId::parse("srv_2").unwrap());
        sqlx::query(
            "INSERT INTO install_keys (server, team, used, sealed) VALUES ('srv_1', 'team_a', 5, 0), \
             ('srv_2', 'team_a', 3, 3)",
        )
        .execute(&stores.pool)
        .await
        .unwrap();
        assert_eq!(
            stores.admit(&accepted, &team, 5, &key(1), None).await.unwrap(),
            InstallAdmission::Accepted
        );
        assert_eq!(stores.own_key_used(&accepted, &team, None, None).await.unwrap(), OwnAdmission::Unsigned);
        assert_eq!(stores.admit(&sealed, &team, 3, &key(2), None).await.unwrap(), InstallAdmission::Spent);
        assert_eq!(stores.own_key_used(&sealed, &team, None, None).await.unwrap(), OwnAdmission::Admitted);
        assert_eq!(
            stores.own_key_used(&sealed, &team, Some(&key(2)), None).await.unwrap(),
            OwnAdmission::Admitted
        );
        assert_eq!(stores.admit(&sealed, &team, 3, &key(3), None).await.unwrap(), InstallAdmission::Taken);
        assert_eq!(stores.admit(&sealed, &team, 3, &key(2), None).await.unwrap(), InstallAdmission::Accepted);
        assert_eq!(stores.admit(&sealed, &team, 2, &key(2), None).await.unwrap(), InstallAdmission::Spent);
    });
}
