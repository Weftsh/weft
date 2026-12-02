//! The `ServerStore` contract: `weft_testkit::server_store_contract!((store, guard))`.

use weft_domain::{EnvTarget, Placement, ProjectId, ServerConnection, ServerId, SshTarget, Timestamp};
use weft_ports::ServerStore;

fn server(id: &str) -> ServerId {
    ServerId::parse(id).unwrap()
}

pub async fn adds_a_new_server_on_its_first_call(store: &impl ServerStore) {
    store.seen(&server("srv_1"), "0.1.0", Some(2048), Timestamp::from_millis(5)).await.unwrap();
    let all = store.list().await.unwrap();
    assert_eq!(all.len(), 1);
    assert_eq!((all[0].first_seen.as_millis(), all[0].last_seen.as_millis()), (5, 5));
    assert_eq!(all[0].memory_mb, Some(2048));
}

pub async fn keeps_the_first_contact_and_updates_the_rest(store: &impl ServerStore) {
    store.seen(&server("srv_1"), "0.1.0", Some(2048), Timestamp::from_millis(5)).await.unwrap();
    store.seen(&server("srv_1"), "0.2.0", None, Timestamp::from_millis(9)).await.unwrap();
    let record = store.list().await.unwrap().remove(0);
    assert_eq!((record.first_seen.as_millis(), record.last_seen.as_millis()), (5, 9));
    assert_eq!((record.agent_version.as_str(), record.memory_mb), ("0.2.0", None));
}

pub async fn lists_servers_by_id(store: &impl ServerStore) {
    for id in ["srv_b", "srv_a", "srv_c"] {
        store.seen(&server(id), "0.1.0", None, Timestamp::from_millis(1)).await.unwrap();
    }
    let ids: Vec<String> = store.list().await.unwrap().iter().map(|r| r.id.to_string()).collect();
    assert_eq!(ids, ["srv_a", "srv_b", "srv_c"]);
}

fn connection(id: &str, host: &str) -> ServerConnection {
    ServerConnection {
        id: server(id),
        target: SshTarget::parse(host, Some("deploy"), Some("2222")).unwrap(),
        public_key: format!("ssh-ed25519 AAAA weft@{id}"),
        sealed_key: vec![1, 2, 3, 255],
        host_key: None,
        created_at: Timestamp::from_millis(7),
    }
}

pub async fn keeps_connections_until_asked_for(store: &impl ServerStore) {
    store.connect(connection("srv_b", "b.example")).await.unwrap();
    store.connect(connection("srv_a", "203.0.113.10")).await.unwrap();
    let ids: Vec<String> = store.connections().await.unwrap().iter().map(|c| c.id.to_string()).collect();
    assert_eq!(ids, ["srv_a", "srv_b"]);
    assert_eq!(store.connection(&server("srv_b")).await.unwrap(), Some(connection("srv_b", "b.example")));
    assert_eq!(store.connection(&server("srv_c")).await.unwrap(), None);
}

pub async fn pins_the_host_key_a_server_first_presented(store: &impl ServerStore) {
    store.connect(connection("srv_a", "203.0.113.10")).await.unwrap();
    store.pin_host_key(&server("srv_a"), "ssh-ed25519 AAAAhost").await.unwrap();
    let pinned = store.connection(&server("srv_a")).await.unwrap().unwrap();
    assert_eq!(pinned.host_key.as_deref(), Some("ssh-ed25519 AAAAhost"));
    store.pin_host_key(&server("srv_never"), "ssh-ed25519 AAAAhost").await.unwrap();
    assert_eq!(store.connection(&server("srv_never")).await.unwrap(), None);
}

fn placement(project: &str, environment: EnvTarget, on: &str, at: u64) -> Placement {
    Placement {
        project: ProjectId::parse(project).unwrap(),
        environment,
        server: server(on),
        memory_mb: 512,
        placed_at: Timestamp::from_millis(at),
    }
}

/// Two servers that both read an app as unplaced each try to place it on themselves (`Placement.tla`): the
/// first placement stays, and the second is told which one won.
pub async fn keeps_the_first_placement_of_an_app_and_says_which_won(store: &impl ServerStore) {
    let first = placement("prj_1", EnvTarget::Production, "srv_a", 1);
    assert_eq!(store.place(first.clone()).await.unwrap(), first);
    let late = placement("prj_1", EnvTarget::Production, "srv_b", 2);
    assert_eq!(store.place(late).await.unwrap(), first, "the first placement stays");
    let preview = placement("prj_1", EnvTarget::Preview, "srv_b", 3);
    assert_eq!(store.place(preview.clone()).await.unwrap(), preview, "previews are an app of their own");
    let other = placement("prj_0", EnvTarget::Production, "srv_b", 4);
    store.place(other.clone()).await.unwrap();
    assert_eq!(store.placements().await.unwrap(), [other, preview, first], "by project, then environment");
}

#[macro_export]
macro_rules! server_store_contract {
    (async $make:expr, $run:path) => {
        mod server_store_contract {
            #[allow(unused_imports)]
            use super::*;
            $crate::__contract_cases!(server_store; async $make, $run; adds_a_new_server_on_its_first_call,
                keeps_the_first_contact_and_updates_the_rest,
                lists_servers_by_id,
                keeps_connections_until_asked_for,
                pins_the_host_key_a_server_first_presented,
                keeps_the_first_placement_of_an_app_and_says_which_won);
        }
    };
    ($make:expr) => {
        mod server_store_contract {
            #[allow(unused_imports)]
            use super::*;
            $crate::__contract_cases!(server_store; sync $make; adds_a_new_server_on_its_first_call,
                keeps_the_first_contact_and_updates_the_rest,
                lists_servers_by_id,
                keeps_connections_until_asked_for,
                pins_the_host_key_a_server_first_presented,
                keeps_the_first_placement_of_an_app_and_says_which_won);
        }
    };
}
