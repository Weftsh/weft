//! `storage.feature`: a team's own bucket, connected with the real CLI against the real control plane, over
//! buckets in memory whose policies a scenario sets.

use cucumber::{given, then, when};
use weft_ports::{ObjectStore, StoreOperation};

use super::comes_to::comes_to;
use super::https::ANSWERED_WITHIN;
use crate::steps::projects::weft_with;
use crate::world::{TOKEN, Weft};

/// Served over HTTP too, so the URLs the control plane signs for its blobs reach it (decision 0058).
#[given(regex = r#"^a bucket "(.+)" that the key "(.+)" opens with the secret "(.+)"$"#)]
async fn a_bucket(world: &mut Weft, name: String, key: String, secret: String) {
    let buckets = world.buckets.as_ref().expect("the control plane is not running");
    let bucket = buckets.make(&name, &key, &secret);
    let clock = std::sync::Arc::clone(world.clock.as_ref().expect("the control plane is not running"));
    super::blobs::serve(&bucket, clock).await;
    world.bucket = Some(bucket);
}

#[given(regex = r"^the bucket's policy refuses to (write|read|delete)$")]
#[when(regex = r"^the bucket's policy refuses to (write|read|delete)$")]
fn the_policy_refuses(world: &mut Weft, operation: String) {
    let bucket = world.bucket.as_ref().expect("no bucket in this scenario");
    bucket.deny(match operation.as_str() {
        "write" => StoreOperation::Put,
        "read" => StoreOperation::Get,
        _ => StoreOperation::Delete,
    });
}

#[when(regex = r#"^I run `(.+)` with the secret "(.+)"$"#)]
async fn i_run_with_the_secret(world: &mut Weft, command: String, secret: String) {
    let outcome = weft_with(world, &command, TOKEN, &[("AWS_SECRET_ACCESS_KEY", &secret)]).await;
    world.last = Some(outcome);
}

#[given(regex = r#"^I ran `(.+)` with the secret "(.+)"$"#)]
async fn i_ran_with_the_secret(world: &mut Weft, command: String, secret: String) {
    let outcome = weft_with(world, &command, TOKEN, &[("AWS_SECRET_ACCESS_KEY", &secret)]).await;
    assert_eq!(outcome.code, 0, "`{command}` failed: {}", outcome.stderr);
}

#[then(regex = r#"^the bucket "(.+)" is empty$"#)]
async fn the_bucket_is_empty(world: &mut Weft, _name: String) {
    let bucket = world.bucket.as_ref().expect("no bucket in this scenario");
    // A policy that refuses listing would hide what is there: look as the owner would.
    let left = bucket.list("").await.unwrap_or_default();
    assert!(left.is_empty(), "the check left {left:?}");
}

/// The agent keeps a build on a thread of its own once it is live: wait, a while at most, for it to arrive.
#[given(regex = r#"^the bucket "(.+)" comes to hold (\S+)'s build$"#)]
#[then(regex = r#"^the bucket "(.+)" comes to hold (\S+)'s build$"#)]
async fn comes_to_hold_the_build(world: &mut Weft, _name: String, project: String) {
    let state = world.control_plane.as_ref().expect("the control plane is not running");
    let id = state.projects().get(&weft_domain::TeamId::first(), &project).await.unwrap().id;
    let bucket = world.bucket.as_ref().expect("no bucket in this scenario");
    let prefix = format!("images/{id}/");
    let look = async || bucket.list(&prefix).await;
    comes_to(ANSWERED_WITHIN, &format!("{project}'s builds, {prefix},"), look, |kept| {
        kept.as_ref().is_ok_and(|kept| kept.iter().any(|key| key.as_str().ends_with(".tar.gz")))
    })
    .await;
}

/// Its owner removes it, or a rule of the bucket's does.
#[given(regex = r#"^the bucket "(.+)" loses (\S+)'s build$"#)]
async fn loses_the_build(world: &mut Weft, _name: String, project: String) {
    let state = world.control_plane.as_ref().expect("the control plane is not running");
    let id = state.projects().get(&weft_domain::TeamId::first(), &project).await.unwrap().id;
    let bucket = world.bucket.as_ref().expect("no bucket in this scenario");
    for key in bucket.list(&format!("images/{id}/")).await.unwrap() {
        bucket.delete(&key).await.unwrap();
    }
}

#[when("the bucket's policy allows everything again")]
fn the_policy_allows_everything(world: &mut Weft) {
    let bucket = world.bucket.as_ref().expect("no bucket in this scenario");
    for operation in StoreOperation::ALL {
        bucket.allow(operation);
    }
}

/// The agent says how the bucket answers it on each call (decision 0169), and notes it from calls made on threads of
/// their own: take turns, a while at most, until what the control plane keeps of the server says so.
#[then(regex = r"^the server comes to say the team's bucket (does not answer|answers) it$")]
async fn the_server_comes_to_say(world: &mut Weft, answers: String) {
    let away = answers == "does not answer";
    let state = world.control_plane.as_deref().expect("the control plane is not running");
    let agent = std::sync::Arc::clone(world.agent.as_ref().expect("no server is connected"));
    // ast-grep-ignore: test-wait-counted-in-looks -- limited by turns, not by a time: #924.
    for _ in 0..250 {
        let servers = state.servers().list(&weft_domain::TeamId::first()).await.unwrap();
        if servers.iter().any(|(server, _)| server.bucket_away.is_some() == away) {
            return;
        }
        let agent = std::sync::Arc::clone(&agent);
        tokio::task::spawn_blocking(move || agent.run_once()).await.unwrap().unwrap();
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    panic!("the server never came to say the team's bucket {answers} it");
}
