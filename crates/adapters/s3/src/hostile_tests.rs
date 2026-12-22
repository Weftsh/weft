//! A bucket at an endpoint its team runs, which answers whatever it likes: an object without end held the memory of
//! whichever process read it.

use weft_ports::{MOST_HELD, ObjectStore, StoreError};
use weft_testkit::TempDir;
use weft_testkit::endless::Endless;

use super::{KEY, S3Location, S3Store, SECRET, key, run};

fn at(endpoint: &str) -> S3Store {
    let location = S3Location {
        endpoint: endpoint.to_owned(),
        region: "us-east-1".to_owned(),
        bucket: "weft".to_owned(),
    };
    S3Store::new(&location, KEY, SECRET, "").unwrap()
}

fn said<T: std::fmt::Debug>(answer: Result<T, StoreError>) -> String {
    match answer {
        Err(StoreError::Unavailable { detail, .. }) => detail,
        other => panic!("{other:?}"),
    }
}

#[test]
fn reads_no_more_of_an_object_without_end_than_it_was_asked_for() {
    run(async {
        let bucket = Endless::start();
        let refused = at(&bucket.url).get_at_most(&key("probe"), 4096).await;
        assert_eq!(said(refused), "it sent more than the 4096 bytes it may");
        bucket.assert_cut_off_at(4096);
        // Another bucket, as the first has counted its longest answer already and would pass with that.
        let bucket = Endless::start();
        assert!(at(&bucket.url).get(&key("held")).await.is_err());
        bucket.assert_cut_off_at(MOST_HELD);
    });
}

/// `get_file` names S3's own most, which no test can send: this names a small one.
#[test]
fn a_file_without_end_is_given_up_on_and_nothing_of_it_is_left_on_the_disk() {
    let (dir, bucket) = (TempDir::new("s3-endless"), Endless::start());
    let to = dir.path().join("fetched.tar.gz");
    let refused = at(&bucket.url).get_file_now("cache/probe", &to, 4096);
    assert_eq!(said(refused), "it sent more than the 4096 bytes it may");
    bucket.assert_cut_off_at(4096);
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
}
