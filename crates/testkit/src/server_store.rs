//! The `ServerStore` contract: `weft_testkit::server_store_contract!((store, guard))`.

use weft_domain::{
    EnvTarget, Placement, ProjectId, ServerConnection, ServerId, ServerLabel, SshTarget, Standing, Timestamp,
};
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
    assert_eq!(store.place(first.clone()).await.unwrap(), Some(first.clone()));
    let late = placement("prj_1", EnvTarget::Production, "srv_b", 2);
    assert_eq!(store.place(late).await.unwrap(), Some(first.clone()), "the first placement stays");
    let preview = placement("prj_1", EnvTarget::Preview, "srv_b", 3);
    let previews = store.place(preview.clone()).await.unwrap();
    assert_eq!(previews, Some(preview.clone()), "previews are an app of their own");
    let other = placement("prj_0", EnvTarget::Production, "srv_b", 4);
    store.place(other.clone()).await.unwrap();
    assert_eq!(store.placements().await.unwrap(), [other, preview, first], "by project, then environment");
}

async fn seen(store: &impl ServerStore, id: &str) {
    store.seen(&server(id), "0.1.0", Some(1024), Timestamp::from_millis(1)).await.unwrap();
}

/// `Autoscaler.tla`'s `Place`: an app is placed only on a server that stands active, so a placement and a
/// drain that meet never leave an app on a server on its way out.
pub async fn places_nothing_on_a_server_that_does_not_stand_active(store: &impl ServerStore) {
    seen(store, "srv_a").await;
    seen(store, "srv_b").await;
    assert!(store.stand(&server("srv_a"), Standing::Active, Standing::Draining, true).await.unwrap());
    let refused = store.place(placement("prj_1", EnvTarget::Production, "srv_a", 1)).await.unwrap();
    assert_eq!(refused, None);
    assert!(store.placements().await.unwrap().is_empty());
    seen(store, "srv_a").await;
    assert_eq!(
        store.list().await.unwrap()[0].standing,
        Standing::Draining,
        "an agent's call changes nothing"
    );
}

/// The re-checks of `Autoscaler.tla`'s `Valid` for drain and undrain: drain only an active server, and only
/// while another stays active; undrain only a draining one.
pub async fn drains_and_undrains_only_as_the_autoscaler_model_allows(store: &impl ServerStore) {
    seen(store, "srv_a").await;
    seen(store, "srv_b").await;
    let (a, b) = (server("srv_a"), server("srv_b"));
    assert!(!store.stand(&a, Standing::Draining, Standing::Active, false).await.unwrap(), "not draining");
    assert!(store.stand(&a, Standing::Active, Standing::Draining, true).await.unwrap());
    assert!(
        !store.stand(&b, Standing::Active, Standing::Draining, true).await.unwrap(),
        "the last active one"
    );
    assert!(store.stand(&a, Standing::Draining, Standing::Active, false).await.unwrap(), "put back to work");
    let standings: Vec<Standing> = store.list().await.unwrap().iter().map(|r| r.standing).collect();
    assert_eq!(standings, [Standing::Active, Standing::Active]);
}

/// And for destroy: retire only a draining server on which no app is placed.
pub async fn retires_only_a_draining_server_that_runs_no_apps(store: &impl ServerStore) {
    seen(store, "srv_a").await;
    seen(store, "srv_b").await;
    let (a, b) = (server("srv_a"), server("srv_b"));
    assert!(!store.retire(&b).await.unwrap(), "an active server is not retired");
    store.place(placement("prj_1", EnvTarget::Production, "srv_b", 1)).await.unwrap();
    store.stand(&b, Standing::Active, Standing::Draining, false).await.unwrap();
    assert!(!store.retire(&b).await.unwrap(), "an app is placed on it");
    store.stand(&a, Standing::Active, Standing::Draining, false).await.unwrap();
    assert!(store.retire(&a).await.unwrap());
    let standings: Vec<Standing> = store.list().await.unwrap().iter().map(|r| r.standing).collect();
    assert_eq!(standings, [Standing::Retired, Standing::Draining]);
}

/// Giving up on a server whose agent never called in: a retired record, only where there is none, which an agent
/// calling in afterwards does not bring back to active.
pub async fn buries_only_a_server_with_no_record(store: &impl ServerStore) {
    seen(store, "srv_called").await;
    let (called, quiet) = (server("srv_called"), server("srv_quiet"));
    assert!(!store.bury(&called, Timestamp::from_millis(5_000)).await.unwrap(), "its agent called in first");
    assert!(store.bury(&quiet, Timestamp::from_millis(5_000)).await.unwrap());
    assert!(!store.bury(&quiet, Timestamp::from_millis(6_000)).await.unwrap(), "once");
    store.seen(&quiet, "0.1.0", Some(2048), Timestamp::from_millis(7_000)).await.unwrap();
    let standings: Vec<(String, Standing)> =
        store.list().await.unwrap().iter().map(|r| (r.id.to_string(), r.standing)).collect();
    assert_eq!(
        standings,
        [("srv_called".to_owned(), Standing::Active), ("srv_quiet".to_owned(), Standing::Retired)],
        "a late call does not bring a buried server back"
    );
    let placed = store.place(placement("prj_1", EnvTarget::Production, "srv_quiet", 8)).await.unwrap();
    assert_eq!(placed, None, "nothing is placed on it");
}

/// A server takes everything until it is labelled, and keeps its labels however often its agent calls.
pub async fn keeps_a_servers_labels_through_its_agents_calls(store: &impl ServerStore) {
    seen(store, "srv_a").await;
    assert_eq!(store.list().await.unwrap()[0].labels, ServerLabel::every());
    let previews = ServerLabel::parse_set("preview").unwrap();
    assert!(store.label(&server("srv_a"), previews.clone()).await.unwrap());
    seen(store, "srv_a").await;
    assert_eq!(store.list().await.unwrap()[0].labels, previews);
    assert!(!store.label(&server("srv_never"), previews).await.unwrap(), "no such server");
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
                keeps_the_first_placement_of_an_app_and_says_which_won,
                places_nothing_on_a_server_that_does_not_stand_active,
                drains_and_undrains_only_as_the_autoscaler_model_allows,
                retires_only_a_draining_server_that_runs_no_apps,
                buries_only_a_server_with_no_record,
                keeps_a_servers_labels_through_its_agents_calls);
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
                keeps_the_first_placement_of_an_app_and_says_which_won,
                places_nothing_on_a_server_that_does_not_stand_active,
                drains_and_undrains_only_as_the_autoscaler_model_allows,
                retires_only_a_draining_server_that_runs_no_apps,
                buries_only_a_server_with_no_record,
                keeps_a_servers_labels_through_its_agents_calls);
        }
    };
}
