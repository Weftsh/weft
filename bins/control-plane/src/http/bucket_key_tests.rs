//! The bucket's key a server was handed, named as it leaves its team (decision 0063).

use std::sync::Arc;

use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use weft_adapter_fakes::FakeBuckets;

use super::super::router;
use super::super::tests::{AGENT_TOKEN, authed, call, state};

/// Removes `srv_1`, which called in, and `srv_2`, which never did, from a team with a bucket or with none: what is said
/// of each one's key.
async fn removed(with_a_bucket: bool) -> [Value; 2] {
    let buckets = Arc::new(FakeBuckets::default());
    buckets.make("acme-weft", "AKIAACME", "s3cr3t-acme");
    let app = router(state().with_buckets(buckets));
    if with_a_bucket {
        let bucket = json!({"endpoint": "https://s3.eu-central-1.amazonaws.com", "region": "eu-central-1",
            "bucket": "acme-weft", "access_key_id": "AKIAACME", "secret_access_key": "s3cr3t-acme"});
        assert_eq!(authed(&app, Method::PUT, "/v1/storage", Some(bucket)).await.0, StatusCode::OK);
    }
    for host in ["203.0.113.10", "203.0.113.11"] {
        let connected = authed(&app, Method::POST, "/v1/servers", Some(json!({"host": host}))).await;
        assert_eq!(connected.0, StatusCode::CREATED, "{}", connected.1);
    }
    let hello = Some(json!({"server": "srv_1", "version": "0.1.0", "memory_mb": 2048}));
    assert_eq!(call(&app, Method::POST, "/v1/agent/claim", hello, Some(AGENT_TOKEN)).await.0, StatusCode::OK);
    let mut said = [Value::Null, Value::Null];
    for (server, said) in ["srv_1", "srv_2"].iter().zip(&mut said) {
        let (status, gone) = authed(&app, Method::POST, &format!("/v1/servers/{server}/remove"), None).await;
        assert_eq!(status, StatusCode::OK, "{gone}");
        assert!(!gone.to_string().contains("s3cr3t-acme"), "the secret itself is said nowhere");
        *said = gone["bucket_key"].clone();
    }
    said
}

#[tokio::test]
async fn removing_a_server_that_called_in_names_the_buckets_key_it_was_handed() {
    let [handed, never] = removed(true).await;
    assert_eq!((&handed["bucket"], &handed["access_key_id"]), (&json!("acme-weft"), &json!("AKIAACME")));
    assert_eq!(
        handed["advice"],
        "srv_1 could read the key AKIAACME of the bucket acme-weft, and the bucket goes on taking it. If you do not \
         trust the server any more, make a new key with the bucket's provider, run `weft storage connect` again with \
         it, then delete AKIAACME"
    );
    assert_eq!(never, Value::Null, "it was never handed anything");
}

#[tokio::test]
async fn removing_a_server_of_a_team_with_no_bucket_says_nothing_of_one() {
    assert_eq!(removed(false).await, [Value::Null, Value::Null]);
}
