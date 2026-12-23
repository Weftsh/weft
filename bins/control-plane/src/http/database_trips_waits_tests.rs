//! What the words of a deploy that waits behind another cost: who is at work is read once, however many deploys wait, and
//! not at all when none is building.

use axum::http::{Method, header};
use serde_json::{Value, json};

use super::super::session_tests::send;
use super::super::tests::{AGENT_TOKEN, TOKEN};
use super::relay::{Counted, Relay, Trip, new_database};
use super::teams::plane;
use crate::http::router;

async fn ask(app: &axum::Router, method: Method, path: &str, body: Option<Value>) -> Value {
    let token = if path.starts_with("/v1/agent/") { AGENT_TOKEN } else { TOKEN };
    let bearer = format!("Bearer {token}");
    let sent = send(app, method, path, &[(header::AUTHORIZATION, bearer.as_str())], body).await;
    assert!(sent.status.is_success(), "{path}: {}", String::from_utf8_lossy(&sent.body));
    serde_json::from_slice(&sent.body).unwrap()
}

/// `path`'s answer, and what it costs once its connections have seen its statements.
async fn read(database: &str, path: &str) -> (Value, Counted) {
    let relay = Relay::to(database).await;
    let app = router(plane(&relay.url).await);
    for _ in 0..super::MOST_CALLS {
        relay.take();
        let answer = ask(&app, Method::GET, path, None).await;
        let made = relay.take();
        if !made.prepares() {
            return (answer, made);
        }
    }
    panic!("{path} still prepares a statement");
}

/// The trips that read jobs, by how a statement that reads one begins.
fn reads_of_jobs(made: &Counted) -> usize {
    let of_jobs = |words: &str| words.starts_with("SELECT id, kind, project, revision, repo");
    made.trips.iter().filter(|trip| matches!(trip, Trip::Ran(words) if of_jobs(words))).count()
}

#[tokio::test]
async fn who_is_at_work_is_read_once_however_many_deploys_wait_and_not_when_none_is_building() {
    let database = new_database("waits").await;
    let app = router(plane(&database).await);
    let hello = json!({"server": "srv_1", "memory_mb": 65536});
    let claim = async || ask(&app, Method::POST, "/v1/agent/claim", Some(hello.clone())).await;
    let deploy = async |name: &str| {
        ask(&app, Method::POST, &format!("/v1/projects/{name}/deployments"), None).await;
    };
    claim().await;
    for name in ["blog", "shop", "docs"] {
        let project = json!({"name": name, "repo": format!("acme/{name}")});
        ask(&app, Method::POST, "/v1/projects", Some(project)).await;
    }
    let shops = "/v1/projects/shop/deployments";
    let (_, none) = read(&database, shops).await;
    let (_, none_of_all) = read(&database, "/v1/projects").await;
    assert_eq!((reads_of_jobs(&none), reads_of_jobs(&none_of_all)), (0, 0), "{none:?} {none_of_all:?}");

    deploy("blog").await;
    assert_eq!(claim().await["job"]["work"]["repo"], "acme/blog");
    deploy("shop").await;
    let (_, one) = read(&database, shops).await;
    let (_, one_of_all) = read(&database, "/v1/projects").await;
    for _ in 0..3 {
        deploy("shop").await;
    }
    deploy("docs").await;
    let (list, four) = read(&database, shops).await;
    let (projects, two_of_all) = read(&database, "/v1/projects").await;

    let waits = |list: &Value| list.as_array().unwrap().iter().filter(|d| d["waits"].is_string()).count();
    assert_eq!(waits(&list), 4, "{list}");
    let newest: Value = projects.as_array().unwrap().iter().map(|p| p["newest"].clone()).collect();
    assert_eq!(waits(&newest), 2, "{projects}");
    assert!(reads_of_jobs(&one) > 0, "{one:?}");
    assert_eq!(four.trips.len(), one.trips.len(), "one waits: {one:?}\nfour wait: {four:?}");
    assert_eq!(two_of_all.trips.len(), one_of_all.trips.len(), "{one_of_all:?}\n{two_of_all:?}");
}
