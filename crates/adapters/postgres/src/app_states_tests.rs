//! What a server says of its certificates crosses from the database once, however many apps it serves.

use weft_domain::SaidTls;

use super::*;
use crate::tests::{fresh, run};

#[test]
fn reads_what_a_server_says_of_its_certificates_once_however_many_apps_it_serves() {
    run(async {
        let (stores, ()) = fresh().await;
        let (team, at) = (TeamId::first(), Timestamp::from_millis(1_797_811_200_000));
        let apps = (0..40).map(|n| ServerApp {
            project: ProjectId::parse("prj_shop").unwrap(),
            revision: format!("rev_{n}"),
            awake: Awake::Running,
            last_visit: None,
            freeze_after: None,
            stands_in_for: None,
            over_memory: None,
        });
        let tls = ServerTls::held([SaidTls {
            host: "shop.example.com".to_owned(),
            state: "refused".to_owned(),
            ..SaidTls::default()
        }]);
        for server in ["srv_1", "srv_2"] {
            let server = ServerId::parse(server).unwrap();
            let said = ServerApps { server, at, apps: apps.clone().collect(), tls: tls.clone() };
            stores.record(&team, said).await.unwrap();
        }
        let rows = stores.word_rows(&team, at).await.unwrap();
        assert_eq!(rows.len(), 80);
        assert_eq!(rows.iter().filter(|row| row.2.is_some()).count(), 2, "one for each server");
        assert!(stores.read(&team, at).await.unwrap().iter().all(|word| word.tls == tls));
    });
}

#[test]
fn a_word_of_certificates_it_cannot_read_leaves_the_servers_apps_to_be_read() {
    run(async {
        let (stores, ()) = fresh().await;
        let (team, at) = (TeamId::first(), Timestamp::from_millis(1_797_811_200_000));
        let server = ServerId::parse("srv_1").unwrap();
        let said = ServerApps { server, at, apps: Vec::new(), tls: ServerTls::default() };
        stores.record(&team, said.clone()).await.unwrap();
        sqlx::query("UPDATE app_state_words SET tls = '{\"hosts\": 1}'").execute(&stores.pool).await.unwrap();
        assert_eq!(stores.read(&team, at).await.unwrap(), [said]);
    });
}
