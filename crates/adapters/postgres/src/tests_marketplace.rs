//! A marketplace service's links on Postgres while the project they are to is deleted, each interleaving forced from a
//! second connection that holds the deletion open.

use std::collections::BTreeSet;
use std::time::Duration;

use weft_domain::marketplace::{MarketplaceName, ServiceChange, ServiceStatus};
use weft_domain::{EnvTarget, ProjectId, ServiceId, TeamId};
use weft_ports::{EnvStore, MarketplaceStore, MarketplaceStoreError, NewLink, StoredEnv};
use weft_testkit::env_store::stored;

use crate::PgStores;
use crate::tests::failover::waiting_on_a_lock;
use crate::tests::{fresh, run};

fn team() -> TeamId {
    TeamId::parse("team_a").unwrap()
}

fn db() -> MarketplaceName {
    MarketplaceName::parse("shop-db").unwrap()
}

fn shop() -> ProjectId {
    ProjectId::parse("prj_shop").unwrap()
}

fn link() -> NewLink {
    let service = Some(ServiceId::parse("svc_a").unwrap());
    let url = StoredEnv { service, ..stored("DATABASE_URL", EnvTarget::Production, b"url", 1) };
    NewLink { project: shop(), targets: BTreeSet::from([EnvTarget::Production]), variables: vec![url] }
}

async fn with_a_service_and_a_project() -> PgStores {
    let (stores, ()) = fresh().await;
    let service = weft_testkit::marketplace_store::service("team_a", "shop-db", "svc_a");
    MarketplaceStore::create(&stores, service).await.unwrap();
    let project = weft_testkit::project_store::project("prj_shop", "team_a", "shop");
    weft_ports::ProjectStore::create(&stores, project).await.unwrap();
    stores
}

/// Deletes `prj_shop` as `delete_project` does, and stops before the end for `meanwhile` to run into it.
async fn deleting_the_project<F: Future<Output = ()>>(stores: &PgStores, meanwhile: F) {
    let mut tx = stores.pool.begin().await.unwrap();
    for step in [
        "SELECT id FROM projects WHERE id = $1 FOR UPDATE",
        "DELETE FROM marketplace_links WHERE project = $1",
    ] {
        sqlx::query(step).bind("prj_shop").execute(&mut *tx).await.unwrap();
    }
    meanwhile.await;
    sqlx::query("DELETE FROM projects WHERE id = $1").bind("prj_shop").execute(&mut *tx).await.unwrap();
    tx.commit().await.unwrap();
}

#[test]
fn a_link_made_while_the_project_is_deleted_leaves_nothing_behind() {
    run(async {
        let stores = with_a_service_and_a_project().await;
        let mut linking = None;
        deleting_the_project(&stores, async {
            let of = stores.clone();
            linking = Some(tokio::spawn(async move { of.link(&team(), &db(), link()).await }));
            while !waiting_on_a_lock(&stores).await {
                tokio::time::sleep(Duration::from_millis(2)).await;
            }
        })
        .await;
        assert_eq!(linking.unwrap().await.unwrap(), Err(MarketplaceStoreError::NoProject));
        assert_eq!(EnvStore::list(&stores, &shop()).await.unwrap(), []);
        assert_eq!(stores.find(&team(), &db()).await.unwrap().unwrap().links, BTreeSet::new());
    });
}

/// A change to where a service stands used to write every link it had read again, a deleted project's among them.
#[test]
fn a_status_change_while_the_project_is_deleted_brings_no_link_back() {
    run(async {
        let stores = with_a_service_and_a_project().await;
        stores.link(&team(), &db(), link()).await.unwrap().unwrap();
        let running = ServiceChange::Status(ServiceStatus::Running);
        let mut changing = None;
        deleting_the_project(&stores, async {
            let of = stores.clone();
            let change = tokio::spawn(async move { of.change(&team(), &db(), running).await });
            // Over at once now, as it touches no link; it used to wait here for the deletion, its links already read.
            while !change.is_finished() && !waiting_on_a_lock(&stores).await {
                tokio::time::sleep(Duration::from_millis(2)).await;
            }
            changing = Some(change);
        })
        .await;
        changing.unwrap().await.unwrap().unwrap().unwrap();
        assert_eq!(stores.find(&team(), &db()).await.unwrap().unwrap().links, BTreeSet::new());
    });
}
