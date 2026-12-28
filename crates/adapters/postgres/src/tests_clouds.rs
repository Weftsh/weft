//! Cloud accounts on Postgres: a server reserved as its account goes, or as another takes its place.

use weft_domain::{CloudAccount, CloudKind, TeamId};
use weft_ports::{CloudStore as _, Disconnected, LimitSet, Reserved};

use super::{fresh, hetzner_allowing, hetzner_server, run};

/// Real concurrency at the end of an account: a server reserved as a person disconnects it refuses them, or is refused;
/// it was kept, its machine made and billed in an account Weft no longer held a token of (`specs/tla/CloudLimit.tla`).
#[test]
fn an_account_is_never_disconnected_from_under_a_server_being_made_in_it() {
    run(async {
        let (stores, ()) = fresh().await;
        for n in 0..20 {
            stores.connect(hetzner_allowing(1)).await.unwrap();
            let (reserving, leaving) = (stores.clone(), stores.clone());
            let reserve = tokio::spawn(async move {
                reserving.reserve(&hetzner_allowing(1), hetzner_server(n), None).await.unwrap()
            });
            let disconnect = tokio::spawn(async move {
                leaving.disconnect(&TeamId::first(), CloudKind::Hetzner).await.unwrap()
            });
            let (reserved, left) = (reserve.await.unwrap(), disconnect.await.unwrap());
            let gone = left == Disconnected::Done;
            assert_ne!(
                reserved == Reserved::Kept,
                gone,
                "srv_{n} is kept, or its account went: never both, nor neither"
            );
            stores.forget(&TeamId::first(), &hetzner_server(n).id).await.unwrap();
        }
    });
}

/// Another account connected as a server is reserved in this one: the server is kept and the connect refused, or the
/// other account is kept and the server refused (`specs/tla/ServerLifecycle.tla`, `must-fail-stale` and
/// `must-fail-unchecked`).
#[test]
fn an_account_is_never_replaced_from_under_a_server_being_made_in_it() {
    run(async {
        let (stores, ()) = fresh().await;
        for n in 0..20 {
            stores.connect(hetzner_allowing(1)).await.unwrap();
            let (reserving, replacing) = (stores.clone(), stores.clone());
            let reserve = tokio::spawn(async move {
                reserving.reserve(&hetzner_allowing(1), hetzner_server(n), None).await.unwrap()
            });
            let other = CloudAccount { sealed_token: vec![2], ..hetzner_allowing(1) };
            let connect = tokio::spawn(async move { replacing.connect_checked(other, &[]).await.unwrap() });
            let came = (reserve.await.unwrap(), connect.await.unwrap());
            let one = [(Reserved::Kept, LimitSet::ServerSince), (Reserved::Replaced, LimitSet::Set)];
            assert!(one.contains(&came), "srv_{n}: {came:?}");
            stores.forget(&TeamId::first(), &hetzner_server(n).id).await.unwrap();
        }
    });
}
