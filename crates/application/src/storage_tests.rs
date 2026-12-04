use weft_adapter_fakes::{FakeBuckets, ManualClock, MemoryStorage, TestSealer};
use weft_domain::{BucketPlace, TeamId};
use weft_ports::{ObjectStore, StorageStore, StoreOperation};
use weft_testkit::block_on;

use super::*;

fn place(bucket: &str) -> BucketPlace {
    BucketPlace::parse("https://s3.eu-central-1.amazonaws.com", "eu-central-1", bucket, None).unwrap()
}

struct World {
    store: MemoryStorage,
    sealer: TestSealer,
    clock: ManualClock,
    buckets: FakeBuckets,
}

impl World {
    fn new() -> Self {
        Self {
            store: MemoryStorage::default(),
            sealer: TestSealer::default(),
            clock: ManualClock::at(5_000),
            buckets: FakeBuckets::default(),
        }
    }

    fn of<'a>(&'a self, team: &'a TeamId) -> Storage<'a, MemoryStorage, TestSealer, ManualClock> {
        Storage { team, store: &self.store, sealer: &self.sealer, clock: &self.clock }
    }
}

#[test]
fn keeps_a_checked_bucket_with_its_secret_sealed_and_leaves_nothing_in_it() {
    let world = World::new();
    let bucket = world.buckets.make("acme-weft", "AKIAACME", "s3cr3t");
    let team = TeamId::first();
    let kept =
        block_on(world.of(&team).connect(&world.buckets, place("acme-weft"), " AKIAACME ", "s3cr3t\n"))
            .unwrap();
    assert_eq!(kept.access_key, "AKIAACME");
    assert!(!String::from_utf8_lossy(&kept.sealed_secret).contains("s3cr3t"));
    assert_eq!(block_on(bucket.list("")), Ok(vec![]));
    let access = block_on(world.of(&team).access()).unwrap().unwrap();
    assert_eq!((access.access_key.as_str(), access.secret.as_str()), ("AKIAACME", "s3cr3t"));
    assert!(!format!("{access:?}").contains("s3cr3t"));
}

#[test]
fn keeps_nothing_when_the_key_lacks_a_permission_and_names_it() {
    let world = World::new();
    let bucket = world.buckets.make("acme-weft", "AKIAACME", "s3cr3t");
    bucket.deny(StoreOperation::Delete);
    let team = TeamId::first();
    let refused = block_on(world.of(&team).connect(&world.buckets, place("acme-weft"), "AKIAACME", "s3cr3t"));
    assert_eq!(
        refused,
        Err(StorageError::Check(StorageCheckError::MissingPermission(StoreOperation::Delete)))
    );
    assert_eq!(block_on(world.store.connection(&team)), Ok(None));
}

#[test]
fn a_wrong_secret_is_refused_and_kept_nowhere() {
    let world = World::new();
    world.buckets.make("acme-weft", "AKIAACME", "s3cr3t");
    let team = TeamId::first();
    let refused = block_on(world.of(&team).connect(&world.buckets, place("acme-weft"), "AKIAACME", "guess"));
    assert!(matches!(refused, Err(StorageError::Check(_))), "{refused:?}");
    assert_eq!(block_on(world.store.connection(&team)), Ok(None));
}

#[test]
fn a_secret_moved_to_another_teams_row_does_not_open() {
    let world = World::new();
    world.buckets.make("acme-weft", "AKIAACME", "s3cr3t");
    let acme = TeamId::first();
    let globex = TeamId::parse("team_globex").unwrap();
    let kept =
        block_on(world.of(&acme).connect(&world.buckets, place("acme-weft"), "AKIAACME", "s3cr3t")).unwrap();
    // Someone with the database copies acme's row to globex.
    block_on(world.store.connect(StorageConnection { team: globex.clone(), ..kept })).unwrap();
    assert_eq!(block_on(world.of(&globex).access()), Err(StorageError::Sealed));
    assert!(block_on(world.of(&acme).access()).unwrap().is_some());
}

#[test]
fn disconnecting_forgets_only_this_teams_bucket() {
    let world = World::new();
    world.buckets.make("acme-weft", "AKIAACME", "s3cr3t");
    world.buckets.make("globex-weft", "AKIAGLOBEX", "other");
    let acme = TeamId::first();
    let globex = TeamId::parse("team_globex").unwrap();
    block_on(world.of(&acme).connect(&world.buckets, place("acme-weft"), "AKIAACME", "s3cr3t")).unwrap();
    block_on(world.of(&globex).connect(&world.buckets, place("globex-weft"), "AKIAGLOBEX", "other")).unwrap();
    assert_eq!(block_on(world.of(&acme).disconnect()), Ok(true));
    assert_eq!(block_on(world.of(&acme).disconnect()), Ok(false));
    assert_eq!(block_on(world.of(&acme).access()), Ok(None));
    assert_eq!(
        block_on(world.of(&globex).access()).unwrap().map(|a| a.place.bucket),
        Some("globex-weft".into())
    );
}

#[test]
fn refuses_empty_keys_before_opening_anything() {
    let world = World::new();
    let team = TeamId::first();
    let refused = block_on(world.of(&team).connect(&world.buckets, place("acme-weft"), "", "s"));
    assert_eq!(refused, Err(StorageError::Invalid(BucketError::AccessKey)));
}

#[test]
fn opens_the_teams_own_bucket_and_none_for_a_team_without_one() {
    let world = World::new();
    let bucket = world.buckets.make("acme-weft", "AKIAACME", "s3cr3t");
    world.buckets.make("globex-weft", "AKIAGLOBEX", "other");
    let (acme, globex) = (TeamId::first(), TeamId::parse("team_globex").unwrap());
    block_on(world.of(&acme).connect(&world.buckets, place("acme-weft"), "AKIAACME", "s3cr3t")).unwrap();
    let opened = block_on(world.of(&acme).open(&world.buckets)).unwrap().unwrap();
    let key = weft_domain::ObjectKey::parse("blobs/prj_1/a.txt").unwrap();
    block_on(opened.put(&key, b"acme's".to_vec())).unwrap();
    assert_eq!(block_on(bucket.get(&key)), Ok(Some(b"acme's".to_vec())), "the bucket acme connected");
    assert!(block_on(world.of(&globex).open(&world.buckets)).unwrap().is_none());
}
