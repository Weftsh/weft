//! What a step's wait for the bucket does when what it looks for is late, and when it never comes. The clock is the
//! test's own (`start_paused`), so no hold-up of a busy machine counts against a limit.

use std::cell::Cell;
use std::time::Duration;

use tokio::time::Instant;
use weft_adapter_fakes::MemoryStore;
use weft_domain::ObjectKey;
use weft_ports::ObjectStore;

use super::{all_come, comes_to, missing};
use crate::steps::https::ANSWERED_WITHIN;

#[tokio::test(start_paused = true)]
async fn ends_as_soon_as_what_it_looks_for_is_there() {
    let looks = Cell::new(0);
    let look = async || {
        looks.set(looks.get() + 1);
        looks.get()
    };
    let started = Instant::now();
    comes_to(ANSWERED_WITHIN, "the bucket", look, |seen| *seen == 3).await;
    assert_eq!(looks.get(), 3);
    assert!(started.elapsed() < ANSWERED_WITHIN, "it waited on for {:?}", started.elapsed());
}

/// A thread that was held up past the whole limit looks once more before it says that nothing came.
#[tokio::test(start_paused = true)]
async fn looks_once_more_after_a_look_that_took_all_the_time() {
    let looks = Cell::new(0);
    let look = async || {
        looks.set(looks.get() + 1);
        tokio::time::advance(Duration::from_millis(20)).await;
        looks.get()
    };
    comes_to(Duration::from_millis(10), "the bucket", look, |seen| *seen == 2).await;
}

#[tokio::test(start_paused = true)]
#[should_panic(
    expected = "images/shop/ never came to hold what was looked for, in 50ms: it lists Ok([ObjectKey(\"images/shop/half\")])"
)]
async fn fails_with_what_the_bucket_lists_instead() {
    let bucket = MemoryStore::default();
    bucket.put(&ObjectKey::parse("images/shop/half").unwrap(), Vec::new()).await.unwrap();
    let look = async || bucket.list("images/shop/").await;
    let holds = |kept: &Result<Vec<ObjectKey>, _>| {
        kept.as_ref().is_ok_and(|keys| keys.iter().any(|key| key.as_str().ends_with(".tar.gz")))
    };
    comes_to(Duration::from_millis(50), "images/shop/", look, holds).await;
}

/// Something that is there at every other look has come once, and is not what came last for ever.
#[tokio::test(start_paused = true)]
async fn what_comes_and_goes_does_not_keep_a_wait_for_the_rest_going() {
    let looks = Cell::new(0);
    let look = async || {
        looks.set(looks.get() + 1);
        let still = if looks.get() % 2 == 0 { vec!["never"] } else { vec!["never", "now and then"] };
        missing(still.into_iter().map(|name| (name.to_owned(), format!("{name} came not"))).collect())
    };
    let started = Instant::now();
    let said = all_come(ANSWERED_WITHIN, look).await.unwrap_err();
    assert!(said.starts_with("never came not"), "{said}");
    assert_eq!(started.elapsed().as_secs(), ANSWERED_WITHIN.as_secs());
}
