//! A build that goes live beside a stop of its project, on Postgres (`Ends` in `specs/tla/ProjectStop.tla`).

use weft_domain::{
    EnvTarget, PassedByStop, ProductionAlias, Project, Revision, RevisionStatus, Stopping, Timestamp,
};
use weft_ports::{DeploymentStore, DeploymentStoreError, ProjectStore};
use weft_testkit::deployment_store::revision;
use weft_testkit::{deployment_store_live, project_store::project};

use crate::PgStores;
use crate::tests::{fresh, run};

async fn stop(stores: &PgStores, shop: &Project) -> Stopping {
    stores.stop_project(&shop.team, &shop.name, "ana", Timestamp::from_millis(9)).await.unwrap()
}

macro_rules! holds_to {
    ($($case:ident),+ $(,)?) => {$(
        #[test]
        fn $case() {
            run(async {
                let (stores, ()) = fresh().await;
                deployment_store_live::$case(&stores, &stores, async |shop: &Project| stop(&stores, shop).await).await;
            });
        }
    )+};
}

holds_to!(
    writes_of_a_stopped_project_only_the_deploy_that_starts_it,
    writes_of_a_project_that_runs_again_what_was_asked_for_since_its_last_stop,
    leaves_production_where_it_is_when_a_stop_comes_between_the_two_writes,
    passes_over_a_build_and_says_why_or_neither,
    goes_live_only_over_the_alias_that_was_read,
    knows_no_deployment_of_a_project_that_is_gone,
);

/// The two writes that put a build live.
#[derive(Debug, Clone, Copy)]
enum Write {
    /// The only one that decides for a preview.
    Ready,
    Live,
}

type Written = Result<Result<(), PassedByStop>, DeploymentStoreError>;

/// shop, with `rev_1` in production, and `rev_2`, which is about to be written: a preview still building, or production's.
async fn about_to(write: Write) -> (PgStores, Project, Revision) {
    let (stores, ()) = fresh().await;
    let shop = project("prj_1", "team_a", "shop");
    stores.create(shop.clone()).await.unwrap();
    let live = revision("rev_1", "prj_1", RevisionStatus::Ready, 1);
    stores.add_revision(live.clone()).await.unwrap();
    stores.save_alias(&shop.id, &pointed_at(&live, ProductionAlias::default()), 0).await.unwrap();
    let made = match write {
        Write::Ready => Revision {
            environment: EnvTarget::Preview,
            ..revision("rev_2", "prj_1", RevisionStatus::Building, 2)
        },
        Write::Live => revision("rev_2", "prj_1", RevisionStatus::Ready, 2),
    };
    stores.add_revision(made.clone()).await.unwrap();
    (stores, shop, made)
}

fn pointed_at(revision: &Revision, mut alias: ProductionAlias) -> ProductionAlias {
    alias.promote(&revision.id, RevisionStatus::Ready, alias.version()).unwrap();
    alias
}

fn writes(stores: &PgStores, write: Write, made: &Revision) -> tokio::task::JoinHandle<Written> {
    let (stores, made) = (stores.clone(), made.clone());
    tokio::spawn(async move {
        match write {
            Write::Ready => stores.make_ready(&made).await,
            Write::Live => {
                let alias = stores.alias(&made.project).await?;
                stores.put_live(&made, &pointed_at(&made, alias), 1).await
            }
        }
    })
}

/// Whether `rev_2` is ready, or live.
async fn stands(stores: &PgStores, write: Write, made: &Revision) -> bool {
    match write {
        Write::Ready => {
            let kept = stores.revision(&made.project, &made.id).await.unwrap().unwrap();
            kept.status == RevisionStatus::Ready
        }
        Write::Live => stores.alias(&made.project).await.unwrap().current() == Some(&made.id),
    }
}

fn stops(stores: &PgStores, shop: &Project) -> tokio::task::JoinHandle<Stopping> {
    let (stores, shop) = (stores.clone(), shop.clone());
    tokio::spawn(async move { stop(&stores, &shop).await })
}

/// Until `many` statements wait for a lock another transaction holds, or `ends` is over without waiting.
async fn until_waiting<T>(stores: &PgStores, many: i64, ends: &tokio::task::JoinHandle<T>) {
    let waiting = "SELECT count(*) FROM pg_stat_activity WHERE datname = current_database() AND wait_event_type = 'Lock'";
    while !ends.is_finished()
        && sqlx::query_scalar::<_, i64>(waiting).fetch_one(&stores.pool).await.unwrap() < many
    {
        tokio::task::yield_now().await;
    }
}

/// The stop has shop's row, and waits as it reads the servers, which the test holds.
#[test]
fn a_build_that_ends_while_its_project_is_being_stopped_waits_for_the_stop_and_is_refused() {
    for write in [Write::Ready, Write::Live] {
        run(async {
            let (stores, shop, made) = about_to(write).await;
            let mut holds = stores.pool.begin().await.unwrap();
            sqlx::query("LOCK TABLE servers IN ACCESS EXCLUSIVE MODE").execute(&mut *holds).await.unwrap();
            let stopping = stops(&stores, &shop);
            until_waiting(&stores, 1, &stopping).await;
            let writing = writes(&stores, write, &made);
            until_waiting(&stores, 2, &writing).await;
            assert!(!writing.is_finished() && !stopping.is_finished(), "{write:?} did not wait for the stop");
            holds.commit().await.unwrap();
            assert!(matches!(stopping.await.unwrap(), Stopping::Stopped(_)));
            assert_eq!(writing.await.unwrap(), Ok(Err(PassedByStop::AskedBefore(shop.name))), "{write:?}");
            assert!(!stands(&stores, write, &made).await, "{write:?}");
        });
    }
}

/// The write waits for the row it changes, which the test holds: it has shop's row by then, the one before the other.
#[test]
fn a_stop_waits_for_a_build_that_is_being_written_and_comes_after_it() {
    for write in [Write::Ready, Write::Live] {
        run(async {
            let (stores, shop, made) = about_to(write).await;
            let mut holds = stores.pool.begin().await.unwrap();
            let row = match write {
                Write::Ready => "SELECT 1 FROM revisions WHERE id = 'rev_2' FOR UPDATE",
                Write::Live => "SELECT 1 FROM aliases WHERE project = 'prj_1' FOR UPDATE",
            };
            sqlx::query(row).execute(&mut *holds).await.unwrap();
            let writing = writes(&stores, write, &made);
            until_waiting(&stores, 1, &writing).await;
            let stopping = stops(&stores, &shop);
            until_waiting(&stores, 2, &stopping).await;
            assert!(!writing.is_finished() && !stopping.is_finished(), "the stop did not wait for {write:?}");
            holds.commit().await.unwrap();
            assert_eq!(writing.await.unwrap(), Ok(Ok(())), "{write:?} was first");
            assert!(matches!(stopping.await.unwrap(), Stopping::Stopped(_)));
            assert!(stands(&stores, write, &made).await, "{write:?}");
        });
    }
}
