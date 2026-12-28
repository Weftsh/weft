//! What the words of a deploy that waits behind another cost: not a trip more than where none is building, however many
//! deploys wait.

use axum::http::{Method, header};
use serde_json::{Value, json};

use super::super::session_tests::send;
use super::super::tests::{AGENT_TOKEN, TOKEN};
use super::relay::{Counted, Relay, new_database, run};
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

#[tokio::test]
async fn who_is_at_work_is_read_in_as_many_trips_however_many_deploys_wait_as_when_none_is_building() {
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
    let trips = |made: [&Counted; 3]| made.map(|made| made.trips.len());
    let none_waits = none.trips.len();
    assert_eq!(trips([&none, &one, &four]), [none_waits; 3], "{none:?}\n{one:?}\n{four:?}");
    let none_waits = none_of_all.trips.len();
    let of_all = [&none_of_all, &one_of_all, &two_of_all];
    assert_eq!(trips(of_all), [none_waits; 3], "{of_all:?}");
}

/// Who has the say over the apps' memory is one trip more, the team's cloud accounts another, and what becomes of the app
/// four, however many of its deploys wait for it: the team's bucket, the moves of it that were cancelled, and, with no
/// bucket, its deployments and which of them is live. None is made while no deploy waits for memory.
#[tokio::test]
async fn what_a_deploy_that_waits_for_memory_says_is_read_only_when_one_does() {
    let database = new_database("waits_memory").await;
    let app = router(plane(&database).await);
    let hello = json!({"server": "srv_1", "memory_mb": 1200, "takes_memory": true});
    let claim = async || ask(&app, Method::POST, "/v1/agent/claim", Some(hello.clone())).await;
    let deploy = async || ask(&app, Method::POST, "/v1/projects/shop/deployments", None).await;
    claim().await;
    let project = json!({"name": "shop", "repo": "acme/shop"});
    ask(&app, Method::POST, "/v1/projects", Some(project)).await;
    deploy().await;
    let job = claim().await["job"]["id"].as_str().unwrap().to_owned();
    let ready = json!({"server": "srv_1", "succeeded": true, "commit": "a".repeat(40)});
    ask(&app, Method::POST, &format!("/v1/agent/jobs/{job}/report"), Some(ready)).await;
    deploy().await;
    deploy().await;

    let shops = "/v1/projects/shop/deployments";
    let (_, fits) = read(&database, shops).await;
    run(&database, "UPDATE projects SET memory_production_mb = 2048").await;
    let (list, short) = read(&database, shops).await;
    let words = "shop needs 2048 MB, and srv_1, where it runs, has room for 1200 MB, and no other server takes it: lower its memory, or connect a server";
    let waits: Vec<_> = list.as_array().unwrap().iter().map(|deploy| deploy["waits"].as_str()).collect();
    assert_eq!(waits, [Some(words), Some(words), None], "{list}");
    assert_eq!(short.trips.len(), fits.trips.len() + 1 + 1 + 4, "{fits:?}\n{short:?}");
}

/// How large a server is that Weft would add is two trips, the team's cloud accounts and the servers made there, however
/// many new apps wait for memory; one where no account is scaled; and none while no app does.
#[tokio::test]
async fn how_large_a_new_server_is_is_read_once_and_only_when_an_app_waits_for_memory() {
    let database = new_database("waits_too_large").await;
    let app = router(plane(&database).await);
    let hello = json!({"server": "srv_1", "memory_mb": 1200, "takes_memory": true});
    ask(&app, Method::POST, "/v1/agent/claim", Some(hello)).await;
    let connect =
        json!({"provider": "hetzner", "region": "fra1", "max_servers": "3", "token": "provider-token"});
    ask(&app, Method::POST, "/v1/clouds", Some(connect)).await;
    let made = ask(&app, Method::POST, "/v1/clouds/hetzner/servers", None).await;
    let hello = json!({"server": made["id"], "memory_mb": 1900, "takes_memory": true});
    ask(&app, Method::POST, "/v1/agent/claim", Some(hello)).await;
    for name in ["shop", "blog", "docs"] {
        let project = json!({"name": name, "repo": format!("acme/{name}")});
        ask(&app, Method::POST, "/v1/projects", Some(project)).await;
        ask(&app, Method::POST, &format!("/v1/projects/{name}/deployments"), None).await;
    }
    let (_, fits) = read(&database, "/v1/projects").await;
    let mut more = Vec::new();
    for (statement, too_large) in [
        ("UPDATE projects SET memory_production_mb = 2048 WHERE name = 'shop'", 1),
        ("UPDATE projects SET memory_production_mb = 2048", 3),
        ("UPDATE team_cloud_accounts SET scaling = 'off'", 0),
    ] {
        run(&database, statement).await;
        let (projects, made) = read(&database, "/v1/projects").await;
        let says = |project: &&Value| {
            let waits = project["newest"]["waits"].as_str().unwrap_or_default();
            waits.contains("needs 2048 MB, and the servers Weft makes in this account have 1900 MB")
        };
        let said = projects.as_array().unwrap().iter().filter(says).count();
        assert_eq!(said, too_large, "{statement}: {projects}");
        more.push(made.trips.len() - fits.trips.len());
    }
    assert_eq!(more, [2, 2, 1], "{fits:?}");
}
