use std::path::Path;

use weft_domain::{BucketArea, CommitNote, ConfigKind, DeploySpec, ObjectKey};
use weft_ports::{ObjectStore, StoreOperation};
use weft_testkit::{TempDir, block_on, traced};

use super::{Keeping, again, note, seal_anew};
use crate::archive::Made;
use crate::kept_file::tests::{there_and_unreadable, unreadable, warned_of};
use crate::sealed::TeamBucket;
use crate::sealed::tests::Sealing;
use crate::shelf;

/// `prj_1`'s `rev_1`, built in `data` as a build job leaves it.
fn built(data: &Path) {
    let builds = data.join("builds/prj_1");
    std::fs::create_dir_all(builds.join("rev_1")).unwrap();
    std::fs::write(builds.join("rev_1/server.py"), b"print('hello')").unwrap();
    let spec = DeploySpec::empty(ConfigKind::Procfile);
    std::fs::write(builds.join("rev_1.deploy.json"), serde_json::to_vec(&spec).unwrap()).unwrap();
}

/// What the build in `bucket` says it was made from, unpacked into `dir`.
fn made_in_bucket(bucket: &Sealing, dir: &Path) -> Made {
    shelf::take(bucket, "prj_1", "rev_1", &dir.join("taken")).unwrap().unwrap().made()
}

fn key() -> ObjectKey {
    ObjectKey::new(BucketArea::Images, "prj_1/rev_1.tar.gz").unwrap()
}

fn in_bucket(bucket: &Sealing) -> bool {
    block_on(ObjectStore::get(&*bucket.store, &key())).unwrap().is_some()
}

/// Keeps `prj_1`'s `rev_1`, which no job is named for.
fn keep(bucket: Result<&TeamBucket, String>, data: &Path, made: &Made) -> Result<(), String> {
    super::keep(bucket, data, ("prj_1", "rev_1"), made, None)
}

#[test]
fn a_build_the_bucket_refused_reaches_it_once_the_bucket_takes_it_even_after_a_restart() {
    let (data, bucket) = (TempDir::new("keeping-refused"), Sealing::default());
    built(data.path());
    bucket.store.deny(StoreOperation::Put);
    let made = Made { commit: Some("abc123".to_owned()), note: Some(CommitNote::new("Fix the cart", "Ada")) };
    let refused = keep(Ok(&bucket), data.path(), &made).unwrap_err();
    assert!(refused.contains("sent again each minute"), "{refused}");
    assert!(note(data.path(), "prj_1", "rev_1").is_file(), "noted on disk, so a restart keeps it");
    assert!(again(&bucket, data.path()).is_empty(), "the bucket still refuses");
    bucket.store.allow(StoreOperation::Put);
    assert_eq!(again(&bucket, data.path()), [("prj_1".to_owned(), "rev_1".to_owned())]);
    assert!(in_bucket(&bucket));
    assert_eq!(made_in_bucket(&bucket, data.path()), made, "what it was made from, kept while it waited");
    assert!(!note(data.path(), "prj_1", "rev_1").exists());
    assert!(again(&bucket, data.path()).is_empty(), "sent once");
}

#[test]
fn a_build_the_bucket_takes_at_once_is_never_noted() {
    let (data, bucket) = (TempDir::new("keeping-taken"), Sealing::default());
    built(data.path());
    keep(Ok(&bucket), data.path(), &Made::default()).unwrap();
    assert!(in_bucket(&bucket));
    assert!(!data.path().join("keeping").exists());
}

#[test]
fn a_waiting_build_no_longer_on_the_server_is_forgotten() {
    let (data, bucket) = (TempDir::new("keeping-gone"), Sealing::default());
    built(data.path());
    bucket.store.deny(StoreOperation::Put);
    keep(Ok(&bucket), data.path(), &Made::default()).unwrap_err();
    std::fs::remove_dir_all(data.path().join("builds/prj_1/rev_1")).unwrap();
    bucket.store.allow(StoreOperation::Put);
    assert!(again(&bucket, data.path()).is_empty());
    assert!(!in_bucket(&bucket));
    assert!(!note(data.path(), "prj_1", "rev_1").exists());
}

/// The scenarios' run found a server's folder there again after its scenario had removed it, holding only `keeping`: its
/// build was still being kept, and noting it to send again made the whole folder anew.
#[test]
fn keeping_a_build_whose_folder_has_gone_makes_no_folder_again() {
    let (dir, bucket) = (TempDir::new("keeping-folder-gone"), Sealing::default());
    let data = dir.path().join("weft");
    built(&data);
    std::fs::remove_dir_all(&data).unwrap();
    let said = keep(Ok(&bucket), &data, &Made::default()).unwrap_err();
    assert!(!data.exists(), "made again: {said}");
    assert!(said.contains("no longer on this server"), "{said}");
    // The folder that goes just after the build was looked for.
    super::wait(&data, "prj_1", "rev_1", &Made::default()).unwrap_err();
    assert!(!data.exists(), "made again by the note alone");
}

#[test]
fn a_build_made_while_the_control_plane_could_not_name_the_bucket_waits_for_it() {
    let (data, bucket) = (TempDir::new("keeping-unnamed"), Sealing::default());
    built(data.path());
    let unnamed = Err("the control plane could not say which".to_owned());
    let refused = keep(unnamed, data.path(), &Made::default());
    assert!(refused.unwrap_err().starts_with("the control plane could not say which"));
    assert_eq!(again(&bucket, data.path()), [("prj_1".to_owned(), "rev_1".to_owned())]);
    assert!(in_bucket(&bucket));
}

#[test]
fn nothing_is_packed_again_while_the_bucket_cannot_be_asked() {
    let (data, bucket) = (TempDir::new("keeping-away"), Sealing::default());
    built(data.path());
    bucket.store.deny(StoreOperation::Put);
    keep(Ok(&bucket), data.path(), &Made::default()).unwrap_err();
    bucket.store.deny(StoreOperation::List);
    bucket.store.allow(StoreOperation::Put);
    assert!(again(&bucket, data.path()).is_empty());
    assert!(!in_bucket(&bucket), "not sent while the bucket cannot say what it holds");
    assert!(note(data.path(), "prj_1", "rev_1").is_file());
}

/// What is at a build's key says nothing of what it is: any server of the team can put something there, and an unsealed
/// one left there would keep this one from ever being taken.
#[test]
fn a_waiting_build_is_sent_over_whatever_the_bucket_already_holds_there() {
    let (data, bucket) = (TempDir::new("keeping-there"), Sealing::default());
    built(data.path());
    bucket.store.deny(StoreOperation::Put);
    keep(Ok(&bucket), data.path(), &Made::default()).unwrap_err();
    bucket.store.allow(StoreOperation::Put);
    block_on(ObjectStore::put(&*bucket.store, &key(), b"put there by another server".to_vec())).unwrap();
    assert_eq!(again(&bucket, data.path()).len(), 1);
    assert_eq!(made_in_bucket(&bucket, data.path()), Made::default());
    assert!(!note(data.path(), "prj_1", "rev_1").exists());
}

#[test]
fn a_build_that_is_not_this_servers_to_keep_is_not_sent_and_not_tried_again() {
    let (data, bucket) = (TempDir::new("keeping-not-its"), Sealing::refusing());
    built(data.path());
    let refused = keep(Ok(&bucket), data.path(), &Made::default()).unwrap_err();
    assert_eq!(refused, "it is not this server's to keep");
    assert!(!in_bucket(&bucket) && !note(data.path(), "prj_1", "rev_1").exists());
    // While its app is live here it is looked at each minute, and packing it each time would be for the same answer.
    assert!(!seal_anew(&bucket, data.path(), "prj_1", "rev_1"), "it would be refused again");
    assert!(seal_anew(&Sealing::default(), data.path(), "prj_1", "rev_1"), "until the key is another");
}

/// A live build with no sealed copy is sent again, each minute until it is: one no server could take back never is.
#[test]
fn a_live_build_too_large_to_take_back_is_packed_once_and_not_each_minute() {
    let (data, bucket) = (TempDir::new("keeping-large"), Sealing::taking_at_most(16));
    built(data.path());
    let anew = |bucket: &TeamBucket| seal_anew(bucket, data.path(), "prj_1", "rev_1");
    let refused = keep(Ok(&bucket), data.path(), &Made::default()).unwrap_err();
    assert!(refused.contains("more than the 16 kept of one"), "{refused}");
    assert!(!in_bucket(&bucket) && !note(data.path(), "prj_1", "rev_1").exists());
    assert!(!anew(&bucket), "it would be refused again");
    assert!(anew(&Sealing::default()), "asked once more when the control plane's key changes");
}

/// Kept by an agent from before the control plane sealed builds, or under a key it signs with no more.
#[test]
fn a_live_build_kept_before_it_could_be_sealed_is_sent_again_once_so_another_server_takes_it() {
    let (data, bucket) = (TempDir::new("keeping-before"), Sealing::default());
    built(data.path());
    let told = [("VERCEL_GIT_COMMIT_SHA", "abc123"), ("VERCEL_GIT_COMMIT_MESSAGE", "Fix the cart")];
    let told = told.map(|(name, value)| (name.to_owned(), value.to_owned()));
    crate::vercel_vars::keep(data.path(), "prj_1", "rev_1", &told).unwrap();
    block_on(ObjectStore::put(&*bucket.store, &key(), b"from an older agent".to_vec())).unwrap();
    let anew = |bucket: &TeamBucket| seal_anew(bucket, data.path(), "prj_1", "rev_1");
    assert!(anew(&bucket));
    assert!(!anew(&bucket), "it waits already");
    assert_eq!(again(&bucket, data.path()).len(), 1);
    let made = Made { commit: Some("abc123".to_owned()), note: Some(CommitNote::new("Fix the cart", "")) };
    assert_eq!(made_in_bucket(&bucket, data.path()), made);
    assert!(!anew(&bucket), "sealed, it is sent no more");
    // The control plane's secret key is changed: it seals under a new one now.
    let changed = Sealing::default();
    assert!(anew(&changed));
    // From a control plane that seals nothing, nothing is gained by sending it.
    assert!(!anew(&Sealing::older()));
}

#[test]
fn a_build_its_app_wrote_into_is_not_sent_as_the_build_that_was_deployed() {
    let (data, bucket) = (TempDir::new("keeping-wrote"), Sealing::default());
    built(data.path());
    let builds = data.path().join("builds/prj_1");
    let hour_ago = std::time::SystemTime::now() - std::time::Duration::from_secs(3_600);
    let at = |path: &str| std::fs::File::options().write(true).open(builds.join(path)).unwrap();
    at("rev_1.deploy.json").set_modified(hour_ago).unwrap();
    std::fs::write(builds.join("rev_1/orders.sqlite"), b"what customers ordered").unwrap();
    assert!(!seal_anew(&bucket, data.path(), "prj_1", "rev_1"));
    assert!(!note(data.path(), "prj_1", "rev_1").exists());
}

#[test]
fn waiting_builds_are_sent_again_once_a_minute() {
    let keeping = Keeping::default();
    assert!(keeping.due(1_000));
    assert!(!keeping.due(60_999));
    assert!(keeping.due(61_000));
}

/// It was sent as one made from nothing known, and its note removed.
#[test]
fn a_waiting_build_whose_note_cannot_be_read_waits_on_and_keeps_no_other_from_being_sent() {
    for cannot_be_read in [unreadable, there_and_unreadable] {
        let (data, bucket) = (TempDir::new("keeping-unread"), Sealing::default());
        built(data.path());
        let builds = data.path().join("builds/prj_1");
        std::fs::create_dir_all(builds.join("rev_2")).unwrap();
        std::fs::copy(builds.join("rev_1.deploy.json"), builds.join("rev_2.deploy.json")).unwrap();
        let made =
            Made { commit: Some("abc123".to_owned()), note: Some(CommitNote::new("Fix the cart", "Ada")) };
        for revision in ["rev_1", "rev_2"] {
            super::wait(data.path(), "prj_1", revision, &made).unwrap();
        }
        let (note, aside) = (note(data.path(), "prj_1", "rev_1"), data.path().join("aside"));
        std::fs::rename(&note, &aside).unwrap();
        cannot_be_read(&note);

        let (sent, events) = traced(|| again(&bucket, data.path()));
        assert_eq!(sent, [("prj_1".to_owned(), "rev_2".to_owned())]);
        assert!(!in_bucket(&bucket), "sent with an empty note");
        assert!(note.is_symlink(), "its note is gone");
        assert_eq!(warned_of(&events, &note), 1, "{events:?}");
        // So it is neither removed to make room, nor noted anew with less than it says.
        assert!(super::waits(data.path(), "prj_1", "rev_1"));
        assert!(!seal_anew(&bucket, data.path(), "prj_1", "rev_1"));

        std::fs::rename(&aside, &note).unwrap();
        assert_eq!(again(&bucket, data.path()), [("prj_1".to_owned(), "rev_1".to_owned())]);
        assert_eq!(made_in_bucket(&bucket, data.path()), made);
    }
}
