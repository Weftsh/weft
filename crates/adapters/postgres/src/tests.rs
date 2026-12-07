//! The port contracts, run against a real Postgres: each test gets a database of its own.
//!
//! `cargo xtask` starts a throwaway Postgres and sets `WEFT_TEST_DATABASE_URL` whenever this crate is
//! affected; to run these by hand, point it at a server where the user may create databases.

use std::future::Future;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

use weft_domain::{EnvTarget, RevisionId, RevisionStatus, ServerId, TeamId, Timestamp};
use weft_ports::{AccountStore, DeploymentStore, JobQueue, ProjectStore};

use super::*;

#[path = "tests_offline.rs"]
mod offline;

#[path = "tests_edges.rs"]
mod edges;

#[path = "tests_billing.rs"]
mod billing;

#[path = "tests_allowances.rs"]
mod allowances;

#[path = "tests_abuse.rs"]
mod abuse;

#[path = "tests_uploads.rs"]
mod uploads;

/// Drives a test on a runtime of its own, as each test runs in its own process under nextest.
fn run<F: Future>(future: F) -> F::Output {
    tokio::runtime::Builder::new_multi_thread().enable_all().build().unwrap().block_on(future)
}

/// Drives a test on a runtime of one thread, so a task it spawns runs only when the test waits on it.
fn on_one_thread<F: Future>(future: F) -> F::Output {
    tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap().block_on(future)
}

/// A fresh, migrated database for one test.
async fn fresh() -> (PgStores, ()) {
    static NEXT: AtomicU32 = AtomicU32::new(0);
    let admin = std::env::var("WEFT_TEST_DATABASE_URL")
        .expect("set WEFT_TEST_DATABASE_URL to a Postgres where databases can be created (`cargo xtask` does this for you)");
    let name = format!("weft_test_{}_{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed));
    let pool = PgPool::connect(&admin).await.unwrap();
    // The name is ours (a prefix, a process id and a counter), so building the statement is safe.
    sqlx::query(sqlx::AssertSqlSafe(format!("CREATE DATABASE {name}"))).execute(&pool).await.unwrap();
    pool.close().await;
    let base = admin.rsplit_once('/').map_or(admin.as_str(), |(base, _)| base);
    (PgStores::connect(&format!("{base}/{name}")).await.unwrap(), ())
}

weft_testkit::project_store_contract!(async fresh(), run);
weft_testkit::account_store_contract!(async fresh(), run);
weft_testkit::deployment_store_contract!(async fresh(), run);
weft_testkit::job_queue_contract!(async fresh(), run);
weft_testkit::server_store_contract!(async fresh(), run);
weft_testkit::move_store_contract!(async fresh(), run);
weft_testkit::edge_store_contract!(async fresh(), run);
weft_testkit::billing_store_contract!(async fresh(), run);
weft_testkit::allowance_store_contract!(async fresh(), run);
weft_testkit::abuse_store_contract!(async fresh(), run);
weft_testkit::env_store_contract!(async fresh(), run);
weft_testkit::log_store_contract!(async fresh(), run);
weft_testkit::metric_store_contract!(async fresh(), run);
weft_testkit::disk_write_store_contract!(async fresh(), run);
weft_testkit::app_state_store_contract!(async fresh(), run);
weft_testkit::uptime_store_contract!(async fresh(), run);
weft_testkit::background_job_store_contract!(async fresh(), run);
weft_testkit::domain_store_contract!(async fresh(), run);
weft_testkit::bypass_store_contract!(async fresh(), run);
weft_testkit::cloud_store_contract!(async fresh(), run);
weft_testkit::activity_store_contract!(async fresh(), run);
weft_testkit::alert_store_contract!(async fresh(), run);
weft_testkit::idempotency_store_contract!(async fresh(), run);
weft_testkit::installation_store_contract!(async fresh(), run);
weft_testkit::storage_store_contract!(async fresh(), run);
weft_testkit::rollout_store_contract!(async fresh(), run);
weft_testkit::change_feed_contract!(async two_feeds(), run);

/// Two control planes' change feeds on one fresh database.
async fn two_feeds() -> ((PgChangeFeed, PgChangeFeed), ()) {
    let (stores, ()) = fresh().await;
    let other = reconnect(&stores).await;
    ((stores.change_feed(), other.change_feed()), ())
}

/// Connects again to the database `stores` uses, as a restarted control plane would.
async fn reconnect(stores: &PgStores) -> PgStores {
    PgStores::connect(&database_url(stores)).await.unwrap()
}

/// The address of the database `stores` uses.
fn database_url(stores: &PgStores) -> String {
    let database = stores.pool.connect_options().get_database().map(str::to_owned).unwrap();
    let admin = std::env::var("WEFT_TEST_DATABASE_URL").unwrap();
    let base = admin.rsplit_once('/').map_or(admin.as_str(), |(base, _)| base);
    format!("{base}/{database}")
}

#[test]
fn migrates_once_however_often_it_connects() {
    run(async {
        let (stores, ()) = fresh().await;
        reconnect(&stores).await;
        let (applied,): (i64,) =
            sqlx::query_as("SELECT count(*) FROM weft_migrations").fetch_one(&stores.pool).await.unwrap();
        assert_eq!(usize::try_from(applied).unwrap(), migrate::COUNT);
    });
}

/// What a restarted control plane finds: everything the last one wrote.
#[test]
fn keeps_projects_deployments_and_jobs_across_a_restart() {
    run(async {
        let (before, ()) = fresh().await;
        before.create(weft_testkit::project_store::project("prj_a", "team_1", "shop")).await.unwrap();
        let ready = weft_testkit::deployment_store::revision("rev_1", "prj_a", RevisionStatus::Ready, 1);
        before.add_revision(ready.clone()).await.unwrap();
        let project = ready.project.clone();
        let mut alias = before.alias(&project).await.unwrap();
        alias.promote(&ready.id, RevisionStatus::Ready, 0).unwrap();
        before.save_alias(&project, &alias, 0).await.unwrap();
        let job = before.enqueue(weft_testkit::job_queue::build_job("job_1", "rev_2", 2)).await.unwrap();
        before.pool.close().await;

        let after = reconnect(&before).await;
        let team = TeamId::parse("team_1").unwrap();
        assert_eq!(after.list(&team).await.unwrap().len(), 1);
        assert_eq!(after.revisions(&project).await.unwrap(), [ready]);
        assert_eq!(after.alias(&project).await.unwrap(), alias);
        assert_eq!(
            after.alias(&project).await.unwrap().current(),
            Some(&RevisionId::parse("rev_1").unwrap())
        );
        assert_eq!(after.get(&job.id).await.unwrap(), Some(job));
    });
}

/// A personal token a control plane from before decision 0066 wrote has no last moment of its own: it reads as
/// working for 90 days from when it was made, and the row an older control plane reads is the one it wrote.
#[test]
fn reads_a_personal_token_written_before_it_ran_out_as_ninety_days_from_when_it_was_made() {
    run(async {
        let (stores, ()) = fresh().await;
        let made = Timestamp::from_millis(5);
        let token = weft_domain::ApiToken {
            id: "tok_1".to_owned(),
            team: TeamId::first(),
            digest: "digest-1".to_owned(),
            login: Some(weft_domain::GitHubLogin::parse("octocat").unwrap()),
            created_at: made,
            expires_at: Timestamp::from_millis(10),
            agent: None,
        };
        stores.add_token(token).await.unwrap();
        let (agent_part,): (Option<i64>,) =
            sqlx::query_as("SELECT expires_at FROM api_tokens").fetch_one(&stores.pool).await.unwrap();
        assert_eq!(agent_part, None, "a control plane one release behind reads it as a personal token");
        sqlx::query("UPDATE api_tokens SET personal_expires_at = NULL").execute(&stores.pool).await.unwrap();
        let read = stores.token("digest-1").await.unwrap().unwrap();
        assert_eq!(read.expires_at, weft_domain::personal_token_expires(made));
    });
}

/// A deployment or build a control plane from before decision 0065 wrote has no environment: it reads as
/// production's for `main` alone, as it meant then, and a preview's for any other branch.
#[test]
fn reads_a_deploy_written_before_it_said_its_environment_as_main_meant_then() {
    run(async {
        let (stores, ()) = fresh().await;
        for (revision, branch) in [("rev_1", "main"), ("rev_2", "feature")] {
            let mut made =
                weft_testkit::deployment_store::revision(revision, "prj_a", RevisionStatus::Ready, 1);
            made.branch = branch.to_owned();
            stores.add_revision(made).await.unwrap();
        }
        stores.enqueue(weft_testkit::job_queue::build_job("job_1", "rev_1", 2)).await.unwrap();
        for sql in ["UPDATE revisions SET environment = NULL", "UPDATE jobs SET environment = NULL"] {
            sqlx::query(sql).execute(&stores.pool).await.unwrap();
        }
        let project = weft_domain::ProjectId::parse("prj_a").unwrap();
        let kept: Vec<_> =
            stores.revisions(&project).await.unwrap().into_iter().map(|r| r.environment).collect();
        assert!(kept.contains(&EnvTarget::Production) && kept.contains(&EnvTarget::Preview), "{kept:?}");
        let job = stores.get(&weft_domain::JobId::parse("job_1").unwrap()).await.unwrap().unwrap();
        assert_eq!(job.kind.app().1, EnvTarget::Production);
    });
}

/// Real concurrency, which the fakes cannot show: many servers claiming at once never share a job.
#[test]
fn hands_each_job_to_one_of_many_servers_claiming_at_once() {
    run(async {
        let (stores, ()) = fresh().await;
        for n in 0..5 {
            stores
                .enqueue(weft_testkit::job_queue::build_job(&format!("job_{n}"), &format!("rev_{n}"), n))
                .await
                .unwrap();
        }
        let claims = (0..20).map(|s| {
            let stores = stores.clone();
            tokio::spawn(async move {
                let server = ServerId::parse(&format!("srv_{s}")).unwrap();
                let any = |_: &weft_domain::Job| true;
                stores.claim(&server, Timestamp::from_millis(0), Duration::from_secs(30), &any).await.unwrap()
            })
        });
        let claims: Vec<_> = claims.collect();
        let mut claimed = Vec::new();
        for claim in claims {
            claimed.extend(claim.await.unwrap().map(|job| job.id.to_string()));
        }
        claimed.sort();
        assert_eq!(claimed, ["job_0", "job_1", "job_2", "job_3", "job_4"]);
    });
}

/// Real concurrency again: ten creates reserving at once against a limit of three keep exactly three, which is
/// what stops a person and the autoscaler (or two control planes) passing the limit together.
#[test]
fn keeps_no_more_servers_than_the_limit_when_many_reserve_at_once() {
    run(async {
        let (stores, ()) = fresh().await;
        weft_ports::CloudStore::connect(&stores, hetzner_allowing(3)).await.unwrap();
        let reservations = (0..10).map(|n| {
            let stores = stores.clone();
            tokio::spawn(
                async move { weft_ports::CloudStore::reserve(&stores, hetzner_server(n)).await.unwrap() },
            )
        });
        let reservations: Vec<_> = reservations.collect();
        let mut kept = 0;
        for reservation in reservations {
            kept += usize::from(reservation.await.unwrap());
        }
        assert_eq!(kept, 3);
        assert_eq!(
            weft_ports::CloudStore::servers(&stores, &weft_domain::TeamId::first()).await.unwrap().len(),
            3
        );
    });
}

fn hetzner_allowing(max: u32) -> weft_domain::CloudAccount {
    weft_domain::CloudAccount {
        team: TeamId::first(),
        kind: weft_domain::CloudKind::Hetzner,
        region: "fsn1".to_owned(),
        max_servers: max,
        scaling: weft_domain::ScalingMode::On,
        sealed_token: vec![1],
        created_at: Timestamp::from_millis(0),
        price: None,
    }
}

fn hetzner_server(n: usize) -> weft_domain::CloudServer {
    weft_domain::CloudServer {
        id: ServerId::parse(&format!("srv_{n}")).unwrap(),
        team: TeamId::first(),
        kind: weft_domain::CloudKind::Hetzner,
        machine: String::new(),
        region: "fsn1".to_owned(),
        created_at: Timestamp::from_millis(0),
    }
}

/// Real concurrency against a limit being lowered: reservations racing a person setting the limit to three never
/// leave more servers kept than the limit that stands (`specs/tla/CloudLimit.tla`).
#[test]
fn a_limit_lowered_while_servers_are_reserved_is_never_passed() {
    run(async {
        let (stores, ()) = fresh().await;
        weft_ports::CloudStore::connect(&stores, hetzner_allowing(10)).await.unwrap();
        let reservations: Vec<_> = (0..10)
            .map(|n| {
                let stores = stores.clone();
                tokio::spawn(async move { weft_ports::CloudStore::reserve(&stores, hetzner_server(n)).await })
            })
            .collect();
        let lowering = {
            let stores = stores.clone();
            tokio::spawn(async move {
                let hetzner = weft_domain::CloudKind::Hetzner;
                weft_ports::CloudStore::set_limit(&stores, &TeamId::first(), hetzner, 3, None).await
            })
        };
        for reservation in reservations {
            reservation.await.unwrap().unwrap();
        }
        lowering.await.unwrap().unwrap();
        let kept = weft_ports::CloudStore::servers(&stores, &TeamId::first()).await.unwrap().len();
        let limit = weft_ports::CloudStore::accounts(&stores, &TeamId::first()).await.unwrap()[0].max_servers;
        assert!(kept <= limit as usize, "{kept} servers kept under a limit of {limit}");
    });
}

/// Real concurrency for background jobs: twenty claims at once hand each due job to one server, and twenty
/// enqueues at once against a limit of five keep five.
#[test]
fn hands_each_background_job_to_one_claim_and_holds_a_project_to_its_most_at_once() {
    use weft_ports::BackgroundJobStore;
    run(async {
        let (stores, ()) = fresh().await;
        let enqueues = (0..20).map(|n| {
            let stores = stores.clone();
            let job = weft_testkit::background_jobs::job(&format!("bgj_{n}"), "prj_shop", 0, 0, 3);
            tokio::spawn(async move { BackgroundJobStore::enqueue(&stores, job, 5).await.is_ok() })
        });
        let enqueues: Vec<_> = enqueues.collect();
        let mut kept = 0;
        for enqueue in enqueues {
            kept += u32::from(enqueue.await.unwrap());
        }
        assert_eq!(kept, 5);
        let shop = [weft_domain::ProjectId::parse("prj_shop").unwrap()];
        let claims = (0..20).map(|s| {
            let (stores, shop) = (stores.clone(), shop.clone());
            tokio::spawn(async move {
                let server = ServerId::parse(&format!("srv_{s}")).unwrap();
                let now = Timestamp::from_millis(1_900_000_000_000);
                BackgroundJobStore::claim(&stores, &shop, &server, now, 2).await.unwrap()
            })
        });
        let claims: Vec<_> = claims.collect();
        let mut claimed = Vec::new();
        for claim in claims {
            claimed.extend(claim.await.unwrap().into_iter().map(|job| job.id.to_string()));
        }
        let handed = claimed.len();
        claimed.sort();
        claimed.dedup();
        assert_eq!((handed, claimed.len()), (5, 5), "every job handed out, none twice: {claimed:?}");
    });
}

/// Whether `sql`, a `SELECT ... FOR UPDATE SKIP LOCKED` of one row, finds it free, asked on a connection of its
/// own from another thread while the caller's thread waits. The caller's runtime is to be a single thread, so
/// nothing it has queued (such as the rollback of a transaction it dropped) can run before the answer.
fn free_to_lock(stores: &PgStores, sql: &'static str) -> Option<String> {
    use sqlx::Connection;
    let url = database_url(stores);
    let ask = std::thread::spawn(move || {
        tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap().block_on(async {
            let mut connection = sqlx::PgConnection::connect(&url).await.unwrap();
            sqlx::query_scalar(sql).fetch_optional(&mut connection).await.unwrap()
        })
    });
    ask.join().unwrap()
}

/// A refused report lets go of the job's row before it returns. Dropping a transaction only queues its rollback,
/// which a task sends later, so the row stayed locked a moment longer, and a claim straight after it, which skips
/// rows another transaction holds, passed the job by: a lapsed lease was not lapsed (seen as a flaky contract test).
#[test]
fn a_refused_report_holds_no_lock_once_it_returns() {
    use weft_domain::Outcome;
    use weft_ports::{BackgroundJobError, BackgroundJobStore};
    on_one_thread(async {
        let (stores, ()) = fresh().await;
        let job = weft_testkit::background_jobs::job("bgj_1", "prj_shop", 0, 0, 3);
        BackgroundJobStore::enqueue(&stores, job.clone(), 5).await.unwrap();
        let stranger = ServerId::parse("srv_stranger").unwrap();
        let report = BackgroundJobStore::report(
            &stores,
            &job.id,
            &stranger,
            1,
            Outcome::Answered(200),
            Timestamp::from_millis(0),
        );
        assert_eq!(report.await, Err(BackgroundJobError::NotHeld));
        let free =
            free_to_lock(&stores, "SELECT id FROM background_jobs WHERE id = 'bgj_1' FOR UPDATE SKIP LOCKED");
        assert_eq!(free.as_deref(), Some("bgj_1"), "the refused report still held the row");
    });
}

/// The same for the job queue: a refused renew lets go of the job's row before it returns, so a claim or an
/// expiry straight after it, both of which skip rows another transaction holds, does not pass the job by.
#[test]
fn a_refused_change_to_a_job_holds_no_lock_once_it_returns() {
    on_one_thread(async {
        let (stores, ()) = fresh().await;
        let job = weft_testkit::job_queue::build_job("job_1", "rev_1", 1);
        JobQueue::enqueue(&stores, job.clone()).await.unwrap();
        let stranger = ServerId::parse("srv_stranger").unwrap();
        let renew =
            JobQueue::renew(&stores, &job.id, &stranger, Timestamp::from_millis(0), Duration::from_secs(60));
        assert!(renew.await.is_err(), "nobody holds the job, so nobody may renew it");
        let free = free_to_lock(&stores, "SELECT id FROM jobs WHERE id = 'job_1' FOR UPDATE SKIP LOCKED");
        assert_eq!(free.as_deref(), Some("job_1"), "the refused renew still held the row");
    });
}
