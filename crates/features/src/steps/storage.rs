//! `storage.feature`: the credential check over a bucket that refuses what its policy lacks.

use cucumber::{given, then, when};
use weft_adapter_fakes::{ManualClock, MemoryStore};
use weft_application::check_storage;
use weft_ports::{ObjectStore, StoreOperation};

use crate::world::Weft;

#[given("a bucket that allows writing, reading and deleting")]
fn a_bucket_that_allows_everything(world: &mut Weft) {
    world.bucket = Some(MemoryStore::default());
}

#[given(regex = r"^a bucket that refuses to (write|read|delete)$")]
fn a_bucket_that_refuses(world: &mut Weft, operation: String) {
    let bucket = MemoryStore::default();
    bucket.deny(match operation.as_str() {
        "write" => StoreOperation::Put,
        "read" => StoreOperation::Get,
        _ => StoreOperation::Delete,
    });
    world.bucket = Some(bucket);
}

#[when("I save its credentials")]
async fn i_save_its_credentials(world: &mut Weft) {
    let bucket = world.bucket.as_ref().expect("no bucket in this scenario");
    world.check = Some(check_storage(bucket, &ManualClock::at(42)).await);
}

#[then("they are accepted")]
fn they_are_accepted(world: &mut Weft) {
    assert_eq!(world.check, Some(Ok(())));
}

#[then("the bucket is empty")]
async fn the_bucket_is_empty(world: &mut Weft) {
    let bucket = world.bucket.as_ref().expect("no bucket in this scenario");
    assert_eq!(bucket.list("").await, Ok(vec![]));
}

#[then(expr = "they are refused with {string}")]
fn they_are_refused_with(world: &mut Weft, text: String) {
    match &world.check {
        Some(Err(error)) => assert!(error.to_string().contains(&text), "{error}"),
        other => panic!("expected a refusal, got {other:?}"),
    }
}
