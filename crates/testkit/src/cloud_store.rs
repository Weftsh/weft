//! The `CloudStore` contract: `weft_testkit::cloud_store_contract!((store, guard))`.

use weft_domain::{CloudAccount, CloudKind, CloudServer, ServerId, Timestamp};
use weft_ports::CloudStore;

fn account(kind: CloudKind, region: &str) -> CloudAccount {
    CloudAccount {
        kind,
        region: region.to_owned(),
        max_servers: 3,
        sealed_token: vec![9, 8, 7, 255],
        created_at: Timestamp::from_millis(5),
    }
}

fn server(id: &str, kind: CloudKind) -> CloudServer {
    CloudServer {
        id: ServerId::parse(id).unwrap(),
        kind,
        machine: format!("m-{id}"),
        region: "fra1".to_owned(),
        created_at: Timestamp::from_millis(6),
    }
}

pub async fn keeps_one_account_per_provider(store: &impl CloudStore) {
    store.connect(account(CloudKind::Vultr, "ams")).await.unwrap();
    store.connect(account(CloudKind::DigitalOcean, "nyc3")).await.unwrap();
    store.connect(account(CloudKind::DigitalOcean, "fra1")).await.unwrap();
    let accounts = store.accounts().await.unwrap();
    assert_eq!(accounts, [account(CloudKind::DigitalOcean, "fra1"), account(CloudKind::Vultr, "ams")]);
    assert!(store.disconnect(CloudKind::Vultr).await.unwrap());
    assert!(!store.disconnect(CloudKind::Vultr).await.unwrap());
    assert_eq!(store.accounts().await.unwrap().len(), 1);
}

pub async fn keeps_the_servers_it_created_until_forgotten(store: &impl CloudStore) {
    store.created(server("srv_b", CloudKind::Hetzner)).await.unwrap();
    store.created(server("srv_a", CloudKind::Hetzner)).await.unwrap();
    let ids: Vec<String> = store.servers().await.unwrap().iter().map(|s| s.id.to_string()).collect();
    assert_eq!(ids, ["srv_a", "srv_b"]);
    assert_eq!(store.servers().await.unwrap()[0], server("srv_a", CloudKind::Hetzner));
    assert!(store.forget(&ServerId::parse("srv_a").unwrap()).await.unwrap());
    assert!(!store.forget(&ServerId::parse("srv_a").unwrap()).await.unwrap());
    assert_eq!(store.servers().await.unwrap().len(), 1);
}

#[macro_export]
macro_rules! cloud_store_contract {
    (async $make:expr, $run:path) => {
        mod cloud_store_contract {
            #[allow(unused_imports)]
            use super::*;
            $crate::__contract_cases!(cloud_store; async $make, $run;
                keeps_one_account_per_provider,
                keeps_the_servers_it_created_until_forgotten);
        }
    };
    ($make:expr) => {
        mod cloud_store_contract {
            #[allow(unused_imports)]
            use super::*;
            $crate::__contract_cases!(cloud_store; sync $make;
                keeps_one_account_per_provider,
                keeps_the_servers_it_created_until_forgotten);
        }
    };
}
