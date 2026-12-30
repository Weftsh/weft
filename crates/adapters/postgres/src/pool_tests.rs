//! What a server said goes with it when it is removed, and nothing of another server does.

use weft_domain::{
    AgentReport, Awake, HygieneBody, ProjectId, ServerApp, ServerApps, ServerTls, TeamId, Timestamp,
};
use weft_ports::{AppStateStore, HygieneStore, MarketplaceStore, ServerStore};

use super::*;
use crate::tests::{fresh, run};

const AT: Timestamp = Timestamp::from_millis(1_797_811_200_000);

/// `id` called in and said what its apps do and how it is patched.
async fn said(stores: &PgStores, id: &str) -> ServerId {
    let (team, server) = (TeamId::first(), ServerId::parse(id).unwrap());
    stores.seen(&server, &team, &AgentReport::new("0.1.9", Some(2048)), AT).await.unwrap();
    let app = ServerApp {
        project: ProjectId::parse("prj_shop").unwrap(),
        revision: "rev_1".to_owned(),
        awake: Awake::Frozen,
        last_visit: None,
        freeze_after: None,
        stands_in_for: None,
        over_memory: None,
    };
    let word = ServerApps { server: server.clone(), at: AT, apps: vec![app], tls: ServerTls::default() };
    AppStateStore::record(stores, &team, word).await.unwrap();
    let hygiene: HygieneBody =
        serde_json::from_value(serde_json::json!({"reboot_required": false, "unattended_upgrades": "active",
                                                    "version_drift": false}))
        .unwrap();
    HygieneStore::record(stores, &team, hygiene.into_report(server.clone(), AT)).await.unwrap();
    server
}

/// The servers whose words, whose apps' states and whose hygiene are kept.
async fn kept(stores: &PgStores) -> [Vec<String>; 3] {
    let all = async |sql: &'static str| -> Vec<String> {
        sqlx::query_scalar(sql).fetch_all(&stores.pool).await.unwrap()
    };
    [
        all("SELECT server FROM app_state_words ORDER BY server").await,
        all("SELECT server FROM app_states ORDER BY server").await,
        all("SELECT server FROM server_hygiene ORDER BY server").await,
    ]
}

#[test]
fn a_removed_server_leaves_nothing_it_said() {
    run(async {
        let (stores, ()) = fresh().await;
        let (gone, stays) = (said(&stores, "srv_gone").await, said(&stores, "srv_stays").await);
        for server in [&gone, &stays] {
            assert!(stores.stand(server, Standing::Active, Standing::Draining, false).await.unwrap());
        }
        assert!(stores.retire(&gone).await.unwrap());
        assert_eq!(kept(&stores).await, [["srv_stays"]; 3]);
    });
}

#[test]
fn the_words_earlier_removals_left_are_forgotten_once() {
    run(async {
        let (stores, ()) = fresh().await;
        for id in ["srv_gone", "srv_taken", "srv_stays"] {
            said(&stores, id).await;
        }
        for left in [
            "UPDATE servers SET standing = 'retired' WHERE id = 'srv_gone'",
            "UPDATE app_state_words SET team = 'team_other' WHERE server = 'srv_taken'",
            "UPDATE server_hygiene SET team = 'team_other' WHERE server = 'srv_taken'",
            include_str!("../migrations/0091_words_of_removed_servers.sql"),
        ] {
            sqlx::raw_sql(left).execute(&stores.pool).await.unwrap();
        }
        assert_eq!(kept(&stores).await, [["srv_stays"]; 3]);
    });
}

/// A name another release wrote: the service is there all the same.
#[test]
fn a_service_whose_name_does_not_read_keeps_its_server() {
    run(async {
        let (stores, ()) = fresh().await;
        let on = said(&stores, "srv_1").await;
        let service = weft_testkit::marketplace_store::service(TeamId::first().as_str(), "shop-db", "svc_a");
        MarketplaceStore::create(&stores, service).await.unwrap();
        sqlx::query("UPDATE marketplace_services SET server = 'srv_1', name = 'Shop DB'")
            .execute(&stores.pool)
            .await
            .unwrap();
        assert!(stores.services_on(&TeamId::first(), &on).await.is_err());
        assert!(stores.stand(&on, Standing::Active, Standing::Draining, false).await.unwrap());
        assert!(!stores.retire(&on).await.unwrap());
    });
}

/// Every column that names a server and is not cleared as the server is removed, and why its rows stay.
const KEPT: &[(&str, &str, &str)] = &[
    ("agent_rollout_servers", "server", "how it took a release, for as long as the rollout names it"),
    ("app_states", "server", "goes with its server's word, by its foreign key"),
    ("challenges", "server", "forgotten as its lease runs out"),
    ("disk_writes", "server", "the project's: read while fresh, and cleared with it"),
    ("install_keys", "server", "which of its keys are spent: a removed server's stay so"),
    ("jobs", "rebuild_server", "the project's builds, cleared with it"),
    ("jobs", "run_server", "the project's commands, cleared with it"),
    ("marketplace_services", "server", "none is left: a server a service is on is not removed"),
    ("metric_minutes", "server", "the project's, cleared with it"),
    ("moves", "from_server", "what happened to the project's apps, cleared with it"),
    ("moves", "to_server", "what happened to the project's apps, cleared with it"),
    ("placements", "server", "none is left: a server with an app placed on it is not removed"),
    ("ssh_installs", "server", "goes with its server's connection, by its foreign key"),
    ("spreads", "server", "none is left: a server an app is spread to is not removed"),
];

#[test]
fn every_table_that_names_a_server_is_cleared_when_it_is_removed_or_says_why_not() {
    run(async {
        let (stores, ()) = fresh().await;
        let named: Vec<(String, String)> = sqlx::query_as(
            "SELECT table_name::text, column_name::text FROM information_schema.columns \
             WHERE table_schema = 'public' AND column_name ~ '(^|_)server$' ORDER BY table_name, column_name",
        )
        .fetch_all(&stores.pool)
        .await
        .unwrap();
        let said: Vec<&str> = SAID.iter().map(|sql| sql.split_whitespace().nth(2).unwrap()).collect();
        for (table, column) in &named {
            let kept = KEPT.iter().any(|(t, c, _)| t == table && c == column);
            assert!(
                said.contains(&table.as_str()) != kept,
                "{table}.{column} names a server: clear it in `retire`, or say in KEPT why its rows stay"
            );
        }
        for (table, column, _) in KEPT {
            assert!(named.iter().any(|(t, c)| t == table && c == column), "{table}.{column} is no column");
        }
    });
}
