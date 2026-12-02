//! The `ServerStore` contract: `weft_testkit::server_store_contract!((store, guard))`.

use weft_domain::{ServerId, Timestamp};
use weft_ports::ServerStore;

fn server(id: &str) -> ServerId {
    ServerId::parse(id).unwrap()
}

pub async fn adds_a_new_server_on_its_first_call(store: &impl ServerStore) {
    store.seen(&server("srv_1"), "0.1.0", Timestamp::from_millis(5)).await.unwrap();
    let all = store.list().await.unwrap();
    assert_eq!(all.len(), 1);
    assert_eq!((all[0].first_seen.as_millis(), all[0].last_seen.as_millis()), (5, 5));
}

pub async fn keeps_the_first_contact_and_updates_the_rest(store: &impl ServerStore) {
    store.seen(&server("srv_1"), "0.1.0", Timestamp::from_millis(5)).await.unwrap();
    store.seen(&server("srv_1"), "0.2.0", Timestamp::from_millis(9)).await.unwrap();
    let record = store.list().await.unwrap().remove(0);
    assert_eq!((record.first_seen.as_millis(), record.last_seen.as_millis()), (5, 9));
    assert_eq!(record.agent_version, "0.2.0");
}

pub async fn lists_servers_by_id(store: &impl ServerStore) {
    for id in ["srv_b", "srv_a", "srv_c"] {
        store.seen(&server(id), "0.1.0", Timestamp::from_millis(1)).await.unwrap();
    }
    let ids: Vec<String> = store.list().await.unwrap().iter().map(|r| r.id.to_string()).collect();
    assert_eq!(ids, ["srv_a", "srv_b", "srv_c"]);
}

#[macro_export]
macro_rules! server_store_contract {
    (async $make:expr, $run:path) => {
        mod server_store_contract {
            #[allow(unused_imports)]
            use super::*;
            $crate::__contract_cases!(server_store; async $make, $run; adds_a_new_server_on_its_first_call,
                keeps_the_first_contact_and_updates_the_rest,
                lists_servers_by_id);
        }
    };
    ($make:expr) => {
        mod server_store_contract {
            #[allow(unused_imports)]
            use super::*;
            $crate::__contract_cases!(server_store; sync $make; adds_a_new_server_on_its_first_call,
                keeps_the_first_contact_and_updates_the_rest,
                lists_servers_by_id);
        }
    };
}
