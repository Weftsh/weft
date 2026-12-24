//! Held claims and builds made ahead (decision 0094): an idle server hears of a deploy it may build for one at work as
//! soon as there is one, without its hold running out.

use weft_ports::{Clock as _, ServerStore, SpreadStore as _};

use super::*;

const APP: &str = "srv_app";

/// srv_app runs `blog` and `shop`, and srv_2 and srv_3 have nothing to do. The team has a bucket, and all three servers
/// the same kind of processor; srv_app carries `labels`.
struct Team {
    state: State,
    app: axum::Router,
}

impl Team {
    async fn new(labels: &str) -> Self {
        let buckets = std::sync::Arc::new(weft_adapter_fakes::FakeBuckets::default());
        buckets.make("acme-weft", "AKIAACME", "s3cr3t-acme");
        let state = state().with_buckets(buckets);
        let team = Self { app: router(state.clone()), state };
        team.asks(APP).await;
        for name in ["blog", "shop"] {
            let project = json!({"name": name, "repo": format!("acme/{name}")});
            call(&team.app, Method::POST, "/v1/projects", Some(project), Some(TOKEN)).await;
            team.deploy(name).await;
            let job = team.asks(APP).await;
            team.reports(APP, &job).await;
        }
        team.connects_its_bucket().await;
        let labels = weft_domain::ServerLabel::parse_set(labels).unwrap();
        let (first, server) = (TeamId::first(), ServerId::parse(APP).unwrap());
        assert!(team.state.servers.label(&first, &server, labels).await.unwrap());
        for idle in ["srv_2", "srv_3"] {
            assert_eq!(team.asks(idle).await, json!({}));
        }
        team
    }

    async fn connects_its_bucket(&self) {
        let bucket = json!({"endpoint": "https://s3.eu-central-1.amazonaws.com", "region": "eu-central-1",
            "bucket": "acme-weft", "access_key_id": "AKIAACME", "secret_access_key": "s3cr3t-acme"});
        let connected = call(&self.app, Method::PUT, "/v1/storage", Some(bucket), Some(TOKEN)).await;
        assert_eq!(connected.0, StatusCode::OK, "{}", connected.1);
    }

    fn hello(server: &str) -> Value {
        json!({"server": server, "memory_mb": 4096, "arch": "x86_64", "builds_ahead": true})
    }

    async fn deploy(&self, name: &str) {
        let path = format!("/v1/projects/{name}/deployments");
        let (status, answer) = call(&self.app, Method::POST, &path, None, Some(TOKEN)).await;
        assert_eq!(status, StatusCode::ACCEPTED, "{answer}");
    }

    /// What `server` is given as it asks, not held.
    async fn asks(&self, server: &str) -> Value {
        let key = key_of(&self.state, "team_default", server);
        call(&self.app, Method::POST, "/v1/agent/claim", Some(Self::hello(server)), Some(&key)).await.1
    }

    async fn reports(&self, server: &str, given: &Value) {
        let key = key_of(&self.state, "team_default", server);
        let id = given["job"]["id"].as_str().unwrap_or_else(|| panic!("{server} was given nothing: {given}"));
        let done = json!({"server": server, "succeeded": true});
        let path = format!("/v1/agent/jobs/{id}/report");
        assert_eq!(
            call(&self.app, Method::POST, &path, Some(done), Some(&key)).await.0,
            StatusCode::OK,
            "{given}"
        );
    }

    /// `server`'s claim, held: it has looked once and found nothing.
    async fn holds(&self, server: &str) -> tokio::task::JoinHandle<(Value, Duration)> {
        let key = key_of(&self.state, "team_default", server);
        let (etag, _) = routes_of(&self.app, &key, server).await;
        let mut hello = Self::hello(server);
        hello["wait_seconds"] = json!(20);
        hello["routes"] = json!(etag);
        let held = claim_as(&self.app, &key, hello);
        subscribed(&self.state, "team_default").await;
        tokio::time::sleep(Duration::from_millis(100)).await;
        assert!(!held.is_finished(), "there is nothing for {server} yet");
        held
    }
}

/// What a held claim was given: whether to build it ahead, and of which repository.
async fn given(held: tokio::task::JoinHandle<(Value, Duration)>) -> (bool, String) {
    let (answer, took) = held.await.unwrap();
    assert!(took < Duration::from_secs(5), "given at once, not as its hold ran out: {took:?}");
    let work = &answer["job"]["work"];
    (work["ahead"] == true, work["repo"].as_str().unwrap_or_else(|| panic!("{answer}")).to_owned())
}

#[tokio::test]
async fn an_idle_server_is_given_a_deploy_made_while_its_server_is_at_work() {
    let team = Team::new("prod,preview,build").await;
    team.deploy("blog").await;
    assert_eq!(team.asks(APP).await["job"]["work"]["repo"], "acme/blog");
    let held = team.holds("srv_2").await;
    team.deploy("shop").await;
    assert_eq!(given(held).await, (true, "acme/shop".to_owned()));
}

/// While srv_app is not at work both deploys are its own. As it takes one, the other is srv_2's.
#[tokio::test]
async fn an_idle_server_is_given_the_other_of_two_deploys_as_their_server_takes_one() {
    let team = Team::new("prod,preview,build").await;
    team.deploy("blog").await;
    team.deploy("shop").await;
    let held = team.holds("srv_2").await;
    assert_eq!(team.asks(APP).await["job"]["work"]["repo"], "acme/blog");
    assert_eq!(given(held).await, (true, "acme/shop".to_owned()));
}

/// Of two build servers, the second is given the second deploy once the first has ended, and not before.
#[tokio::test]
async fn an_idle_server_is_given_the_second_deploy_of_an_app_as_the_first_ends() {
    let team = Team::new("prod,preview").await;
    team.deploy("shop").await;
    team.deploy("shop").await;
    assert_eq!(team.asks(APP).await, json!({}), "it waits for a build server");
    let ahead = team.asks("srv_2").await;
    assert_eq!(ahead["job"]["work"]["ahead"], true, "{ahead}");
    let held = team.holds("srv_3").await;
    team.reports("srv_2", &ahead).await;
    let first = team.asks(APP).await;
    assert_eq!(first["job"]["work"]["built_ahead"], true, "{first}");
    assert_eq!(first["job"]["work"]["memory_mb"], 512, "it runs on srv_app: {first}");
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert!(!held.is_finished(), "the first is not live yet");
    team.reports(APP, &first).await;
    assert_eq!(team.asks(APP).await, json!({}), "it hands the second over");
    assert_eq!(given(held).await, (true, "acme/shop".to_owned()));
}

/// srv_2 runs a spread of shop, so it sets memory aside for it: a build it makes ahead is not what runs there.
#[tokio::test]
async fn a_build_made_ahead_says_nothing_of_memory_also_where_its_app_runs() {
    let team = Team::new("prod,preview").await;
    let shop = team.state.projects().get(&TeamId::first(), "shop").await.unwrap().id;
    let now = team.state.clock.now();
    let spread = weft_domain::Spread {
        team: TeamId::first(),
        project: shop,
        server: ServerId::parse("srv_2").unwrap(),
        memory_mb: 512,
        phase: weft_domain::SpreadPhase::Starting,
        made_at: now,
        left_at: None,
    };
    assert!(team.state.servers.spread(spread, weft_domain::failover::cutoff(now)).await.unwrap());
    team.deploy("shop").await;
    assert_eq!(team.asks(APP).await, json!({}), "it waits for a build server");
    let ahead = team.asks("srv_2").await;
    assert_eq!(ahead["job"]["work"]["ahead"], true, "{ahead}");
    assert_eq!(ahead["job"]["work"].get("memory_mb"), None, "{ahead}");
}

/// The first ends as it fails on srv_2, with srv_app still at work: the second is srv_3's then and there.
#[tokio::test]
async fn an_idle_server_is_given_the_second_deploy_as_the_first_fails_elsewhere() {
    let team = Team::new("prod,preview,build").await;
    team.deploy("blog").await;
    assert_eq!(team.asks(APP).await["job"]["work"]["repo"], "acme/blog");
    team.deploy("shop").await;
    let ahead = team.asks("srv_2").await;
    team.deploy("shop").await;
    let held = team.holds("srv_3").await;
    let key = key_of(&team.state, "team_default", "srv_2");
    let failed = json!({"server": "srv_2", "succeeded": false, "detail": "npm run build exited with 1"});
    let path = format!("/v1/agent/jobs/{}/report", ahead["job"]["id"].as_str().unwrap());
    assert_eq!(call(&team.app, Method::POST, &path, Some(failed), Some(&key)).await.0, StatusCode::OK);
    assert_eq!(given(held).await, (true, "acme/shop".to_owned()));
}

/// A build made ahead is kept in the team's bucket: whether there is one is asked at each look, not once a hold.
#[tokio::test]
async fn a_held_claim_knows_that_the_teams_bucket_was_disconnected_or_connected_meanwhile() {
    let team = Team::new("prod,preview,build").await;
    team.deploy("blog").await;
    assert_eq!(team.asks(APP).await["job"]["work"]["repo"], "acme/blog");
    let held = team.holds("srv_2").await;
    let gone = call(&team.app, Method::DELETE, "/v1/storage", None, Some(TOKEN)).await;
    assert_eq!(gone.0, StatusCode::OK, "{}", gone.1);
    team.deploy("shop").await;
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert!(!held.is_finished(), "it could not hand the build over");
    team.connects_its_bucket().await;
    team.deploy("shop").await;
    assert_eq!(given(held).await, (true, "acme/shop".to_owned()));
}
