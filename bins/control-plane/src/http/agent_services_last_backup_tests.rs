//! A delete that waits for a last backup, at the routes: what a person is answered and shown, what the service's server is
//! told, what is deployed again once that server says that the backup is complete, and what the activity log says of it.

use weft_domain::Activity;
use weft_ports::Clock;

use super::super::super::marketplace_tests::built;
use super::work::{backed_up, backs_up_to_a_bucket, in_hand, said};
use super::*;

const DB: &str = "/v1/marketplace/services/db";

/// `db` runs on `srv_1`, whose key this is, has a bucket, and is linked to the production of each of `projects`.
async fn linked(projects: &[&str]) -> (State, Router, String) {
    let (state, app) = servers_with_services().await;
    let (team, report) =
        (TeamId::first(), AgentReport { runs_services: true, ..AgentReport::new("0.1.0", None) });
    state.servers.called(&server("srv_1"), &team, &report, state.clock.now()).await.unwrap();
    backs_up_to_a_bucket(&state, "db").await;
    for project in projects {
        built(&state, &app, project).await;
        let (status, answer) =
            authed(&app, Method::PUT, &format!("{DB}/links/{project}"), Some(json!({"no_redeploy": true})))
                .await;
        assert_eq!(status, StatusCode::OK, "{answer}");
    }
    let key = key(&state, OURS, "srv_1");
    (state, app, key)
}

/// What the control plane does on the side is done: nothing in memory waits for anything else.
async fn settled() {
    for _ in 0..200 {
        tokio::task::yield_now().await;
    }
}

/// How many deploys of its production `project` has had.
async fn deploys(app: &Router, project: &str) -> usize {
    let (_, listed) = authed(app, Method::GET, &format!("/v1/projects/{project}/deployments"), None).await;
    listed.as_array().unwrap().iter().filter(|one| one["branch"] == "main").count()
}

async fn variables(app: &Router, project: &str) -> usize {
    let (_, env) = authed(app, Method::GET, &format!("/v1/projects/{project}/env"), None).await;
    env["variables"].as_array().unwrap().len()
}

async fn log(state: &State, newest: u32) -> Vec<Activity> {
    state.activity.recent(&TeamId::first(), newest as _).await.unwrap()
}

#[tokio::test]
async fn a_service_is_deleted_and_its_projects_deployed_again_once_its_server_says_that_its_last_backup_is_complete()
 {
    let (state, app, key) = linked(&["shop"]).await;
    let (status, asked_for) = authed(&app, Method::DELETE, DB, None).await;
    assert_eq!(status, StatusCode::ACCEPTED, "{asked_for}");
    let last = work::backup(&app, "db").await;
    let first = json!({"id": last["id"], "bucket": "backups", "object": last["object_key"]});
    assert_eq!(asked_for, json!({"service": "db", "deleted": false, "last_backup": first}));
    assert_eq!(authed(&app, Method::DELETE, DB, None).await, (StatusCode::ACCEPTED, asked_for));

    assert_eq!(
        shown(&app, "db").await,
        stands("backing_up", Some("deleted once this last backup is complete"))
    );
    let told = in_hand(&app, &key, "svc_db").await.expect("the last backup");
    assert_eq!(asked(&app, &key).await.get("deleted"), None, "its data stays until then");
    settled().await;
    assert_eq!((variables(&app, "shop").await, deploys(&app, "shop").await), (1, 1));

    assert_eq!(says(&app, &key, "srv_1", said("svc_db", &told["id"], &backed_up())).await, 1);
    settled().await;
    assert_eq!(authed(&app, Method::GET, DB, None).await.0, StatusCode::NOT_FOUND);
    assert_eq!((variables(&app, "shop").await, deploys(&app, "shop").await), (0, 2));
    let told = asked(&app, &key).await;
    assert_eq!((ids(&told), &told["deleted"]), (vec!["svc_cache"], &json!(["svc_db"])));

    let said: Vec<_> =
        log(&state, 3).await.into_iter().map(|entry| (entry.by, entry.what, entry.done)).collect();
    let of =
        |how: &str| ("the operator's token".to_owned(), format!("marketplace.delete {DB} ({how})"), true);
    assert_eq!(
        said,
        [
            ("weft".to_owned(), "deleted the marketplace service db".to_owned(), true),
            of("its last backup is under way, not deleted yet"),
            of("began its last backup, not deleted yet"),
        ]
    );
}

#[tokio::test]
async fn a_service_whose_last_backup_fails_stays_and_nothing_is_deployed_again() {
    let (state, app, key) = linked(&["shop"]).await;
    authed(&app, Method::DELETE, DB, None).await;
    let work = in_hand(&app, &key, "svc_db").await.unwrap()["id"].clone();
    let failed = json!({"how": "failed", "why": "the bucket is full"});
    says(&app, &key, "srv_1", said("svc_db", &work, &failed)).await;
    // Late, and it was not so.
    says(&app, &key, "srv_1", said("svc_db", &work, &backed_up())).await;
    settled().await;
    let why = "not deleted, as its last backup failed: the bucket is full";
    assert_eq!(shown(&app, "db").await, stands("running", Some(why)));
    assert_eq!((variables(&app, "shop").await, deploys(&app, "shop").await), (1, 1));
    assert_eq!(asked(&app, &key).await.get("deleted"), None);
    let entry = log(&state, 1).await.remove(0);
    assert_eq!((entry.what.as_str(), entry.done), ("did not delete the marketplace service db", false));
}

#[tokio::test]
async fn the_word_that_it_is_complete_said_twice_and_to_two_control_planes_deploys_each_project_again_once() {
    let (state, app, key) = linked(&["shop", "blog"]).await;
    authed(&app, Method::DELETE, DB, None).await;
    let work = in_hand(&app, &key, "svc_db").await.unwrap()["id"].clone();
    let word = || said("svc_db", &work, &backed_up());
    let other = router(state.clone());
    tokio::join!(says(&app, &key, "srv_1", word()), says(&other, &key, "srv_1", word()));
    says(&other, &key, "srv_1", word()).await;
    settled().await;
    assert_eq!((deploys(&app, "shop").await, deploys(&app, "blog").await), (2, 2));
}

#[tokio::test]
async fn a_delete_with_no_redeploy_deploys_nothing_again_once_the_service_is_gone() {
    let (_, app, key) = linked(&["shop"]).await;
    authed(&app, Method::DELETE, &format!("{DB}?no_redeploy=true"), None).await;
    let work = in_hand(&app, &key, "svc_db").await.unwrap()["id"].clone();
    says(&app, &key, "srv_1", said("svc_db", &work, &backed_up())).await;
    settled().await;
    assert_eq!((variables(&app, "shop").await, deploys(&app, "shop").await), (0, 1));
}

/// No request is there to answer with `kept` by then (decision 0109).
#[tokio::test]
async fn a_project_that_cannot_be_deployed_again_is_in_the_activity_log_with_why() {
    let (state, app, key) = linked(&["shop", "blog"]).await;
    authed(&app, Method::DELETE, DB, None).await;
    let (status, stopped) = authed(&app, Method::POST, "/v1/projects/blog/stop", Some(json!({}))).await;
    assert_eq!(status, StatusCode::OK, "{stopped}");
    let work = in_hand(&app, &key, "svc_db").await.unwrap()["id"].clone();
    says(&app, &key, "srv_1", said("svc_db", &work, &backed_up())).await;
    settled().await;
    assert_eq!((deploys(&app, "shop").await, deploys(&app, "blog").await), (2, 1));
    let entry = log(&state, 1).await.remove(0);
    assert_eq!(entry.what, "did not deploy blog again without the variables of db");
    assert_eq!((entry.by.as_str(), entry.done), ("weft", false));
    assert!(
        entry.why.contains("Nothing was deployed again") && entry.why.contains("stopped"),
        "{}",
        entry.why
    );
}

#[tokio::test]
async fn a_dry_run_says_that_a_last_backup_comes_first_and_what_is_deployed_again_after_it() {
    let (state, app, _) = linked(&["shop"]).await;
    let (status, would) = authed(&app, Method::DELETE, &format!("{DB}?dry_run=true"), None).await;
    assert_eq!((status, &would["deleted"], &would["dry_run"]), (StatusCode::OK, &json!(true), &json!(true)));
    assert_eq!(would["last_backup"], json!({"bucket": "backups"}));
    assert_eq!(would["projects"], json!([{"project": "shop", "environments": ["production"]}]));
    assert_eq!(would["redeploys"][0]["branch"], "main");
    assert_eq!(shown(&app, "db").await, stands("running", None));
    let entry = log(&state, 1).await.remove(0);
    assert_eq!((entry.what, entry.done), (format!("marketplace.delete {DB} (dry run, not done)"), false));
}
