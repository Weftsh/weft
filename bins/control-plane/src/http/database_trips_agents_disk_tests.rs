//! A report of what each app wrote to its server's disk is kept whole or not at all.

use axum::http::{Method as Verb, StatusCode, header};
use serde_json::{Value, json};
use weft_domain::ProjectId;
use weft_ports::DiskWriteStore;

use super::super::super::session_tests::send;
use super::super::relay::{new_database, run};
use super::super::teams;
use super::{SERVER, body};
use crate::http::router;

/// The first app's measure is taken back before the last one's is refused.
#[tokio::test]
async fn a_report_of_disks_that_fails_half_way_is_answered_503_and_keeps_nothing() {
    let database = new_database("half_a_report").await;
    let state = teams::plane(&database).await;
    teams::two_teams(&state, 3).await;
    let (app, key) = (router(state.clone()), teams::key_of(&state, SERVER));
    let path = "/v1/agent/disk";
    let mut report = body(&state, "disk", path, "").await.unwrap();
    let projects: Vec<_> =
        report["apps"].as_array().unwrap().iter().map(|app| app["project"].clone()).collect();
    let sent = async |report: &Value| {
        send(&app, Verb::POST, path, &[(header::AUTHORIZATION, &key)], Some(report.clone())).await.status
    };
    let kept = async || {
        let mut kept = Vec::new();
        for project in &projects {
            let project = ProjectId::parse(project.as_str().unwrap()).unwrap();
            kept.push(state.disk_writes.read(&project, 0).await.unwrap());
        }
        kept
    };
    assert_eq!(sent(&report).await, StatusCode::OK);
    let before = kept().await;
    assert!(before.len() == 3 && before.iter().all(|measures| measures.len() == 1), "{before:?}");
    let refused = "ALTER TABLE disk_writes ADD CONSTRAINT refused CHECK (writes NOT LIKE '%:7,%') NOT VALID";
    run(&database, refused).await;
    report["apps"][0]["writes"] = json!({"files": 0, "bytes": 0});
    report["apps"][1]["writes"] = json!({"files": 2, "bytes": 2});
    report["apps"][2]["writes"] = json!({"files": 7, "bytes": 7});
    assert_eq!(sent(&report).await, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(kept().await, before);
}
