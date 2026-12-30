//! Which server is told of the backup or restore in hand, and which of its words end it (`specs/tla/ServiceOps.tla`).

use weft_application::WorkDoes;
use weft_application::marketplace::backup_secret_context;
use weft_domain::marketplace::{
    BackupKey, Dump, MarketplaceBackupConfig, ServiceChange, Sha256Hex, WORK_LASTS,
};
use weft_domain::{BucketPlace, CronSchedule};
use weft_ports::MarketplaceStore;

use super::super::assigned;
use super::*;

pub(super) const BUCKET_SECRET: &str = "made-up-bucket-secret";
const SHA: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

/// The first team's `named` runs on `srv_1`, and has a bucket for its backups.
pub(super) async fn backs_up_to_a_bucket(state: &State, named: &str) {
    let of = on(state, OURS, named, "srv_1");
    let started = ServiceChange::Started { port: 20_001 };
    state.marketplace.change(&of.team, &of.id, &server("srv_1"), started).await.unwrap().unwrap();
    let place = BucketPlace::parse("https://s3.example.com", "auto", "backups", Some("weft")).unwrap();
    let context = backup_secret_context(&of.id, &of.team, &place, "AKIAEXAMPLE");
    let config = MarketplaceBackupConfig {
        service: of.id,
        team: of.team,
        place,
        key: BackupKey::Own {
            access_key: "AKIAEXAMPLE".to_owned(),
            sealed_secret: state.sealer.seal(BUCKET_SECRET, &context),
        },
        schedule: None,
        connected_at: Timestamp::from_millis(1),
    };
    state.marketplace.set_backup_config(config).await.unwrap();
}

pub(super) async fn loses_its_key(state: &State, named: &str) {
    let of = on(state, OURS, named, "srv_1");
    let config = state.marketplace.backup_config(&of.team, &of.id).await.unwrap().unwrap();
    let key = BackupKey::Own { access_key: "AKIAEXAMPLE".to_owned(), sealed_secret: vec![9, 9, 9] };
    let closed = MarketplaceBackupConfig { key, ..config };
    state.marketplace.set_backup_config(closed).await.unwrap();
}

/// A person asks for `what` (`backups` or `restore`) of `named`.
pub(super) async fn begins(app: &Router, named: &str, what: &str, body: Option<Value>) {
    let path = format!("/v1/marketplace/services/{named}/{what}");
    let (status, answer) = authed(app, Method::POST, &path, body).await;
    assert!(status.is_success(), "{answer}");
}

/// The newest backup of `named`, as `weft marketplace backups` has it.
pub(super) async fn backup(app: &Router, named: &str) -> Value {
    let path = format!("/v1/marketplace/services/{named}/backups");
    let (_, mut answer) = authed(app, Method::GET, &path, None).await;
    answer.as_array_mut().unwrap().remove(0)
}

/// `db` and `cache`, both running and with a bucket, on `srv_1`, whose key this is, and a backup of `db` in hand.
async fn a_backup_in_hand() -> (State, Router, String) {
    let (state, app) = servers_with_services().await;
    for named in ["db", "cache"] {
        backs_up_to_a_bucket(&state, named).await;
    }
    begins(&app, "db", "backups", None).await;
    let key = key(&state, OURS, "srv_1");
    (state, app, key)
}

/// What the server with `key` is told is in hand on `service`.
pub(super) async fn in_hand(app: &Router, key: &str, service: &str) -> Option<Value> {
    let told = asked(app, key).await;
    let one = told["services"].as_array().unwrap().iter().find(|one| one["id"] == service).unwrap().clone();
    one.get("work").cloned()
}

pub(super) fn said(service: &str, work: &Value, end: &Value) -> Value {
    json!([{"id": service, "state": {"is": "running", "port": 20001}, "ended": {"id": work, "end": end}}])
}

pub(super) fn backed_up() -> Value {
    json!({"how": "backed_up", "bytes": 42, "sha256": SHA})
}

#[tokio::test]
async fn a_server_is_told_of_a_backup_and_of_its_restore_and_the_end_of_both_is_kept() {
    let (state, app, key) = a_backup_in_hand().await;
    let made = backup(&app, "db").await;
    let of = on(&state, OURS, "db", "srv_1");
    let work = state.marketplace.find(&of.team, &of.name).await.unwrap().unwrap().work.unwrap();
    let bucket = json!({"endpoint": "https://s3.example.com", "region": "auto", "bucket": "backups",
        "prefix": "weft", "access_key_id": "AKIAEXAMPLE", "secret_access_key": BUCKET_SECRET});
    let told = in_hand(&app, &key, "svc_db").await.unwrap();
    let command = ["pg_dump", "--username=weft_dump", "--format=custom", "--file={path}", "neondb"];
    assert_eq!(
        told,
        json!({"id": work.id.as_str(), "until": work.until.as_millis(), "object": made["object_key"],
            "bucket": bucket, "task": {"kind": "back_up", "command": command}})
    );
    assert_eq!(made["created_at"].as_u64().unwrap() + WORK_LASTS.as_millis() as u64, work.until.as_millis());
    assert_eq!(in_hand(&app, &key, "svc_cache").await, None, "nothing is in hand on it");

    assert_eq!(says(&app, &key, "srv_1", said("svc_db", &told["id"], &backed_up())).await, 1);
    let kept = backup(&app, "db").await;
    assert_eq!((&kept["status"], &kept["bytes"]), (&json!("complete"), &json!(42)));
    assert_eq!(in_hand(&app, &key, "svc_db").await, None);

    begins(&app, "db", "restore", Some(json!({"backup": made["id"]}))).await;
    let told = in_hand(&app, &key, "svc_db").await.unwrap();
    let command = ["sh", "/etc/weft/restore.sh", "{path}"];
    assert_eq!(
        (&told["task"], &told["object"]),
        (&json!({"kind": "restore", "command": command, "bytes": 42, "sha256": SHA}), &made["object_key"])
    );
    says(&app, &key, "srv_1", said("svc_db", &told["id"], &json!({"how": "restored"}))).await;
    assert_eq!(shown(&app, "db").await, stands("running", None));
}

/// `Hear` in the model, at the routes: twice, late, for another service, and from a server it does not run on.
#[tokio::test]
async fn a_word_on_any_work_but_the_one_in_hand_changes_nothing() {
    let (state, app, own) = a_backup_in_hand().await;
    let first = in_hand(&app, &own, "svc_db").await.unwrap()["id"].clone();
    let end = backed_up();
    for (team, id) in [(OURS, "srv_2"), ("team_other", "srv_9")] {
        let other = key(&state, team, id);
        assert_eq!(says(&app, &other, id, said("svc_db", &first, &end)).await, 0, "{id}");
    }
    let newer = json!({"how": "moved"});
    for (service, work, end) in [
        ("svc_cache", &first, &end),
        ("svc_db", &json!("wrk_none"), &end),
        ("svc_db", &json!("no id"), &end),
        ("svc_db", &first, &json!({"how": "restored"})),
        ("svc_db", &first, &newer),
    ] {
        assert_eq!(says(&app, &own, "srv_1", said(service, work, end)).await, 1, "{service} {work}");
    }
    assert_eq!(backup(&app, "db").await["status"], "pending");
    assert_eq!(shown(&app, "db").await.0, "backing_up");

    says(&app, &own, "srv_1", said("svc_db", &first, &end)).await;
    begins(&app, "db", "backups", None).await;
    let failed = json!({"how": "failed", "why": "late"});
    for word in [end, failed] {
        says(&app, &own, "srv_1", said("svc_db", &first, &word)).await;
        assert_eq!(shown(&app, "db").await.0, "backing_up", "the second is in hand");
    }
    let (_, listed) = authed(&app, Method::GET, "/v1/marketplace/services/db/backups", None).await;
    let mut states: Vec<_> = listed.as_array().unwrap().iter().map(|one| one["status"].clone()).collect();
    states.sort_by_key(ToString::to_string);
    assert_eq!(states, ["complete", "pending"]);
}

#[tokio::test]
async fn a_server_that_waits_hears_of_a_backup_its_schedule_begins() {
    let (mut state, app) = servers_with_services().await;
    // Past the first minute after the schedule came.
    state.clock = std::sync::Arc::new(weft_adapter_fakes::ManualClock::at(120_000));
    backs_up_to_a_bucket(&state, "db").await;
    let of = on(&state, OURS, "db", "srv_1");
    let config = state.marketplace.backup_config(&of.team, &of.id).await.unwrap().unwrap();
    let schedule = Some(CronSchedule::parse("* * * * *").unwrap());
    state.marketplace.set_backup_config(MarketplaceBackupConfig { schedule, ..config }).await.unwrap();
    let mut news = state.changes.subscribe_all();
    crate::service_backups::look(&state).await;
    assert_eq!(shown(&app, "db").await.0, "backing_up");
    assert!(news.has_changed().unwrap());
    news.mark_unchanged();
    crate::service_backups::look(&state).await;
    assert!(!news.has_changed().unwrap(), "none is due");
}

#[tokio::test]
async fn why_it_failed_is_kept_cut_to_a_length_and_none_is_done_without_a_size_and_a_sha_256() {
    let (_, app, own) = a_backup_in_hand().await;
    let long = "no space ".repeat(10_000);
    let no_digest = json!({"how": "backed_up", "bytes": 42, "sha256": "none"});
    let no_size = json!({"how": "backed_up", "bytes": u64::MAX, "sha256": SHA});
    for (end, says_why) in [
        (json!({"how": "failed", "why": long}), "no space"),
        (no_digest, "no size and SHA-256"),
        (no_size, "no size and SHA-256"),
    ] {
        let work = in_hand(&app, &own, "svc_db").await.unwrap()["id"].clone();
        // The service stopped with it: how the work ended counts first.
        let mut word = said("svc_db", &work, &end);
        word[0]["state"] = json!({"is": "stopped", "why": "it ended with 137"});
        assert_eq!(says(&app, &own, "srv_1", word).await, 1);
        assert_eq!(shown(&app, "db").await, stands("stopped", Some("it ended with 137")));
        let (_, listed) = authed(&app, Method::GET, "/v1/marketplace/services/db/backups", None).await;
        let whys = listed.as_array().unwrap().iter().filter_map(|one| one["detail"].as_str());
        let whys: Vec<_> = whys.filter(|why| why.contains(says_why)).collect();
        assert!(!whys.is_empty() && whys.iter().all(|why| why.len() <= 4_096), "{says_why}");
        says(&app, &own, "srv_1", json!([running("svc_db")])).await;
        begins(&app, "db", "backups", None).await;
    }
}

/// No template of the catalog says so yet.
#[tokio::test]
async fn a_server_is_told_to_start_a_service_anew_with_the_path_of_its_backup_and_no_command() {
    let (state, _, _) = a_backup_in_hand().await;
    let (team, on) = (TeamId::parse(OURS).unwrap(), server("srv_1"));
    let its_own = state.marketplace().on_server(&team, &on).await.unwrap();
    let mut work = its_own.to_run.into_iter().find_map(|one| one.work).unwrap();
    let dump = Dump { bytes: 42, sha256: Sha256Hex::parse(SHA).unwrap() };
    work.does = WorkDoes::StartAnew("/data/dump.rdb", dump);
    assert_eq!(
        serde_json::to_value(assigned(&work).task).unwrap(),
        json!({"kind": "start_anew", "backup_at": "/data/dump.rdb", "bytes": 42, "sha256": SHA})
    );
}
