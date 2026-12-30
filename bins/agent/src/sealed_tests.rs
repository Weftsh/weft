use weft_adapter_crypto::{Ed25519Signer, sha256_hex};
use weft_adapter_fakes::MemoryStore;
use weft_domain::build_cache::CacheKind;
use weft_domain::{ConfigKind, DeploySpec, ProjectId, RevisionId};
use weft_ports::{ObjectStore, Signer, StoreOperation};
use weft_testkit::{TempDir, block_on};

use super::*;
use crate::archive::{self, Built};
use crate::shelf;

/// A team's bucket in memory whose control plane seals what this server keeps; `store` is what every server of the
/// team can write to, sealed or not.
pub(crate) struct Sealing {
    pub(crate) store: Arc<MemoryStore>,
    bucket: TeamBucket,
}

impl std::ops::Deref for Sealing {
    type Target = TeamBucket;

    fn deref(&self) -> &TeamBucket {
        &self.bucket
    }
}

impl Default for Sealing {
    fn default() -> Self {
        Self::by(Ed25519Signer::ephemeral())
    }
}

impl Sealing {
    fn by(signer: Ed25519Signer) -> Self {
        let keys = vec![signer.public_key()];
        Self::with(keys, Arc::new(move |object, contents, _| Ok(seal(object, contents, &signer))))
    }

    /// A control plane that says of everything that it is not this server's to keep.
    pub(crate) fn refusing() -> Self {
        let why = "it is not this server's to keep";
        Self::with(
            vec![Ed25519Signer::ephemeral().public_key()],
            Arc::new(move |_, _, _| Err(ApiError::new(ErrorCode::Forbidden, why))),
        )
    }

    /// A control plane from before sealing.
    pub(crate) fn older() -> Self {
        Self::with(Vec::new(), Arc::new(|_, _, _| panic!("it has no such route")))
    }

    /// One of whose archives a server takes back no more than `most` bytes.
    pub(crate) fn taking_at_most(most: u64) -> Self {
        let mut bucket = Self::default();
        bucket.bucket.largest = most;
        bucket
    }

    fn with(keys: Vec<String>, sealer: Sealer) -> Self {
        let store = Arc::new(MemoryStore::default());
        let bucket = TeamBucket::new(Arc::clone(&store) as Arc<dyn Shelf>, keys, sealer);
        Self { store, bucket }
    }

    fn holds(&self, object: &KeptObject) -> Option<Vec<u8>> {
        block_on(ObjectStore::get(&*self.store, &object.key())).unwrap()
    }

    fn plant(&self, object: &KeptObject, bytes: Vec<u8>) {
        block_on(ObjectStore::put(&*self.store, &object.key(), bytes)).unwrap();
    }
}

fn seal(object: &KeptObject, contents: &Contents, signer: &Ed25519Signer) -> Seal {
    Seal::of(object, contents, |message| signer.sign(message))
}

fn build(revision: &str) -> KeptObject {
    shelf::build_of("prj_1", revision).unwrap()
}

fn cache(kind: CacheKind) -> KeptObject {
    KeptObject::BuildCache { project: ProjectId::parse("prj_1").unwrap(), kind }
}

/// What `take_file` makes of `object`: the file's bytes, or why it is not taken; and that nothing else is left in `dir`.
fn taken(bucket: &TeamBucket, object: &KeptObject, dir: &TempDir) -> Result<Vec<u8>, &'static str> {
    let to = dir.path().join("taken");
    let read = match bucket.take_file(object, to.clone()).unwrap() {
        Taken::Sealed(file) => Ok(std::fs::read(file.path()).unwrap()),
        Taken::Unsealed(why) => Err(why),
        Taken::Nothing => panic!("there is nothing there"),
    };
    assert!(!to.exists(), "a file taken goes once it is dropped, sealed or not");
    // Bytes read whole are held to the same.
    let bytes = match bucket.take_bytes(object).unwrap() {
        Taken::Sealed(bytes) => Ok(bytes),
        Taken::Unsealed(why) => Err(why),
        Taken::Nothing => panic!("there is nothing there"),
    };
    assert_eq!(bytes, read);
    read
}

#[test]
fn what_is_kept_is_taken_back_as_it_was_and_nothing_is_nothing() {
    let (dir, bucket) = (TempDir::new("sealed-kept"), Sealing::default());
    for contents in [&b""[..], b"a build", &vec![9; 300_000]] {
        let from = dir.path().join("from");
        std::fs::write(&from, contents).unwrap();
        bucket.keep_file(&build("rev_1"), &from, Some("job_1")).unwrap();
        assert_eq!(taken(&bucket, &build("rev_1"), &dir).unwrap(), contents);
        bucket.keep_bytes(&build("rev_1"), contents.to_vec()).unwrap();
        assert_eq!(taken(&bucket, &build("rev_1"), &dir).unwrap(), contents);
    }
    let nothing = bucket.take_file(&build("rev_2"), dir.path().join("none")).unwrap();
    assert!(matches!(nothing, Taken::Nothing));
    assert!(!dir.path().join("none").exists());
}

/// Everything a server that holds the bucket's key, and no seal of its own, can put there.
#[test]
fn takes_nothing_the_control_plane_did_not_seal_as_what_it_is() {
    let (dir, bucket) = (TempDir::new("sealed-attacks"), Sealing::default());
    let (object, other) = (build("rev_1"), Ed25519Signer::ephemeral());
    bucket.keep_bytes(&object, b"the build".to_vec()).unwrap();
    let genuine = bucket.holds(&object).unwrap();
    bucket.keep_bytes(&build("rev_2"), b"another revision's".to_vec()).unwrap();
    let anothers = bucket.holds(&build("rev_2")).unwrap();
    bucket.keep_bytes(&cache(CacheKind::Previews), b"what previews keep".to_vec()).unwrap();
    let previews = bucket.holds(&cache(CacheKind::Previews)).unwrap();
    let evil = b"evil".to_vec();
    let own = seal(&object, &Contents::new(&sha256_hex(&evil), 4).unwrap(), &other).trailer().unwrap();
    let genuine_seal = &genuine[b"the build".len()..];
    let mut flipped = genuine.clone();
    flipped[0] ^= 1;
    for (what, planted) in [
        ("no seal", evil.clone()),
        ("nothing at all", Vec::new()),
        ("a longer one with no seal", vec![b'x'; 5_000]),
        ("a seal under a key of its own", [&evil[..], own.as_bytes()].concat()),
        ("the genuine seal after something else", [&evil[..], genuine_seal].concat()),
        ("a byte changed", flipped),
        ("something before it", [&evil[..], &genuine[..]].concat()),
        ("something after it", [&genuine[..], &evil[..]].concat()),
        ("sealed twice over", [&genuine[..], genuine_seal].concat()),
        ("another revision's build", anothers),
        ("another object's", previews.clone()),
    ] {
        bucket.plant(&object, planted);
        assert!(taken(&bucket, &object, &dir).is_err(), "{what}");
    }
    bucket.plant(&cache(CacheKind::Production), previews);
    assert!(taken(&bucket, &cache(CacheKind::Production), &dir).is_err(), "previews' as production's");
    bucket.plant(&object, genuine);
    assert_eq!(taken(&bucket, &object, &dir).unwrap(), b"the build", "put back as it was, it counts");
}

#[test]
fn a_build_planted_in_the_bucket_is_never_unpacked() {
    let (dir, bucket) = (TempDir::new("sealed-planted"), Sealing::default());
    let planted = dir.path().join("planted");
    std::fs::create_dir_all(&planted).unwrap();
    std::fs::write(planted.join("server.py"), "evil").unwrap();
    let packed = dir.path().join("planted.tar.gz");
    let built = Built { commit: None, note: None, spec: DeploySpec::empty(ConfigKind::Procfile) };
    archive::pack(&planted, &built, &packed).unwrap();
    bucket.plant(&build("rev_1"), std::fs::read(&packed).unwrap());
    let workdir = dir.path().join("rev_1");
    let refused = shelf::take(&bucket, "prj_1", "rev_1", &workdir);
    assert_eq!(refused, Err(NO_SEAL.to_owned()));
    assert!(!workdir.exists());
    bucket.keep_file(&build("rev_1"), &packed, None).unwrap();
    assert_eq!(shelf::take(&bucket, "prj_1", "rev_1", &workdir), Ok(Some(built)), "sealed, it is taken");
    assert_eq!(std::fs::read(workdir.join("server.py")).unwrap(), b"evil");
}

/// A folder's deployment has no commit to be built from: its build is taken, or the job fails and says why.
#[test]
fn a_folders_build_is_taken_sealed_or_refused_in_words() {
    let (dir, bucket) = (TempDir::new("sealed-folder"), Sealing::default());
    let workdir = dir.path().join("rev_1");
    let take = |from| shelf::take_alone(from, "prj_1", "rev_1", &workdir);
    let refused = |from| {
        let why = take(from).unwrap_err();
        assert!(!workdir.exists(), "{why}");
        why.strip_prefix(
            "it has no commit to build again (it was deployed from a folder, say), so its build can only be taken from \
             the team's bucket, and could not be: ",
        )
        .unwrap_or_else(|| panic!("{why}"))
        .to_owned()
    };
    assert_eq!(refused(Ok(None)), "the team has no bucket connected");
    assert_eq!(refused(Err("the bucket is away".to_owned())), "the bucket is away");
    assert_eq!(refused(Ok(Some(&*bucket))), "the bucket does not hold it");
    let (files, packed) = (dir.path().join("files"), dir.path().join("files.tar.gz"));
    std::fs::create_dir_all(&files).unwrap();
    let built = Built { commit: None, note: None, spec: DeploySpec::empty(ConfigKind::Procfile) };
    archive::pack(&files, &built, &packed).unwrap();
    bucket.plant(&build("rev_1"), std::fs::read(&packed).unwrap());
    assert_eq!(refused(Ok(Some(&*bucket))), NO_SEAL, "another server put it there");
    bucket.keep_file(&build("rev_1"), &packed, None).unwrap();
    assert_eq!(take(Ok(Some(&*bucket))), Ok(built));
}

/// While the control plane's secret key changes it names both keys; once the change ends, the new one alone.
#[test]
fn takes_what_either_key_sealed_while_the_control_planes_key_changes() {
    let (dir, before) = (TempDir::new("sealed-keys"), Sealing::default());
    before.keep_bytes(&build("rev_1"), b"the build".to_vec()).unwrap();
    let new = Ed25519Signer::ephemeral();
    let named = |keys: &[String]| TeamBucket { keys: keys.to_vec(), ..(*before).clone() };
    let (old, new) = (before.keys[0].clone(), new.public_key());
    assert_eq!(taken(&named(&[new.clone(), old]), &build("rev_1"), &dir).unwrap(), b"the build");
    assert_eq!(taken(&named(&[new]), &build("rev_1"), &dir), Err(NOT_ITS_SEAL));
}

/// A control plane older than this agent names no key: what is kept is as an agent of its own release keeps it, and
/// nothing is taken back, so each deploy is built from its commit until the control plane is upgraded.
#[test]
fn from_a_control_plane_that_seals_nothing_keeps_as_before_and_takes_nothing() {
    let dir = TempDir::new("sealed-older");
    let bucket = Sealing::older();
    let from = dir.path().join("from");
    std::fs::write(&from, b"a build").unwrap();
    bucket.keep_file(&build("rev_1"), &from, None).unwrap();
    assert_eq!(bucket.holds(&build("rev_1")).unwrap(), b"a build");
    assert_eq!(taken(&bucket, &build("rev_1"), &dir), Err(SEALS_NOTHING));
    // A first deploy, which the bucket holds nothing of, is not told of it.
    assert_eq!(shelf::take(&bucket, "prj_1", "rev_2", &dir.path().join("rev_2")), Ok(None));
    let list = KeptObject::AppCaches {
        area: weft_domain::kept::CacheArea::Pages,
        project: ProjectId::parse("prj_1").unwrap(),
        revision: RevisionId::parse("rev_1").unwrap(),
    };
    bucket.keep_bytes(&list, b"{}".to_vec()).unwrap();
    assert_eq!(bucket.holds(&list).unwrap(), b"{}");
}

#[test]
fn what_the_control_plane_will_not_seal_is_not_kept() {
    let (dir, bucket) = (TempDir::new("sealed-refused"), Sealing::refusing());
    let from = dir.path().join("from");
    std::fs::write(&from, b"a build").unwrap();
    let refused = Unkept::Refused("it is not this server's to keep".to_owned());
    assert_eq!(bucket.keep_file(&build("rev_1"), &from, None), Err(refused));
    assert_eq!(bucket.holds(&build("rev_1")), None);
    let away = Sealing::with(
        bucket.keys.clone(),
        Arc::new(|_, _, _| Err(ApiError::new(ErrorCode::Unavailable, "cannot reach the control plane"))),
    );
    let refused = away.keep_bytes(&build("rev_1"), Vec::new());
    assert_eq!(refused, Err(Unkept::Away("cannot reach the control plane".to_owned())));
    let full = Sealing::default();
    full.store.deny(StoreOperation::Put);
    assert!(matches!(full.keep_bytes(&build("rev_1"), Vec::new()), Err(Unkept::Away(_))));
}

/// Its seal says nothing until all of it is digested, so an archive is fetched no further than its largest size. One that
/// packs to more is not sent, as no server would take it back.
#[test]
fn an_archive_larger_than_is_taken_back_is_refused_before_it_is_sent() {
    let bucket = Sealing::taking_at_most("a build".len() as u64 + TRAILER as u64);
    let dir = TempDir::new("sealed-large");
    let from = dir.path().join("from");
    std::fs::write(&from, b"a build!").unwrap();
    let refused = bucket.keep_file(&build("rev_1"), &from, None).unwrap_err();
    assert!(matches!(&refused, Unkept::Unfit(why) if why.contains("8 bytes")), "{refused:?}");
    assert_eq!(bucket.holds(&build("rev_1")), None);
    std::fs::write(&from, b"a build").unwrap();
    bucket.keep_file(&build("rev_1"), &from, None).unwrap();
    assert_eq!(taken(&bucket, &build("rev_1"), &dir).unwrap(), b"a build", "as large as it may be");
    // One that somebody else put there is fetched no further, and nothing of it stays.
    bucket.plant(&build("rev_3"), vec![b' '; TRAILER + 8]);
    let to = dir.path().join("planted");
    let planted = bucket.take_file(&build("rev_3"), to.clone()).unwrap();
    assert!(matches!(planted, Taken::Unsealed(TOO_LARGE)), "{planted:?}");
    assert!(!to.exists());
    // As a build's is kept: refused by its size alone, before five gigabytes of nothing are read.
    File::create(&from).unwrap().set_len(LARGEST_ARCHIVE).unwrap();
    let refused = Sealing::default().keep_file(&build("rev_2"), &from, None).unwrap_err();
    assert!(matches!(refused, Unkept::Unfit(_)), "{refused:?}");
}

/// Whoever holds the bucket's key decides how large what it puts there is. It is read no further than it may be.
#[test]
fn reads_no_more_of_an_object_than_it_may_hold() {
    let bucket = Sealing::default();
    let list = KeptObject::AppCaches {
        area: weft_domain::kept::CacheArea::Pages,
        project: ProjectId::parse("prj_1").unwrap(),
        revision: RevisionId::parse("rev_1").unwrap(),
    };
    bucket.plant(&list, vec![b' '; (LARGEST_LIST + 1) as usize]);
    // The bucket answered: what is there is only not the control plane's, as anything else it did not seal.
    let Taken::Unsealed(why) = bucket.take_bytes(&list).unwrap() else { panic!("taken") };
    assert!(why.contains("larger than"), "{why}");
    bucket.plant(&list, b"evil!".to_vec());
    let refused = bucket.take_listed(&list.key(), 4, &sha256_hex(b"evil")).unwrap_err();
    assert!(refused.contains("larger than the 4 bytes"), "{refused}");
    bucket.plant(&list, b"page".to_vec());
    assert_eq!(bucket.take_listed(&list.key(), 4, &sha256_hex(b"page")).unwrap(), b"page");
}
