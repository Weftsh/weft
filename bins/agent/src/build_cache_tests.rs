use std::sync::OnceLock;

use weft_domain::build_cache::CacheKind;
use weft_ports::{BuildCache, ObjectStore};
use weft_testkit::{TempDir, block_on};

use super::{ProjectCache, cache_of};
use crate::archive;
use crate::sealed::tests::Sealing;

/// A build's cache in `data`, from `bucket` where there is one, not made ready yet.
fn cache(data: &TempDir, kind: CacheKind, bucket: Option<&Sealing>) -> ProjectCache {
    ProjectCache {
        project: "prj_1".to_owned(),
        kind,
        folder: data.path().join("cache/prj_1"),
        forced: false,
        bucket: bucket.map(|bucket| (**bucket).clone()),
        log: data.path().join("build.log"),
        ready: OnceLock::new(),
    }
}

/// A production build's cache in `data`, made ready, holding `bytes` in its home.
fn holding(data: &TempDir, bytes: usize) -> ProjectCache {
    let cache = cache(data, CacheKind::Production, None);
    let home = cache.home();
    std::fs::create_dir_all(home.join(".npm")).unwrap();
    std::fs::write(home.join(".npm/download"), vec![7u8; bytes]).unwrap();
    cache
}

fn log(data: &TempDir) -> String {
    std::fs::read_to_string(data.path().join("build.log")).unwrap_or_default()
}

fn holds_anything(cache: &ProjectCache) -> bool {
    cache.ready.get().unwrap().as_ref().unwrap().holds_anything()
}

#[test]
fn drops_a_cache_grown_past_the_limit_and_says_so() {
    let data = TempDir::new("weft-agent-cache-past");
    let cache = holding(&data, 2 << 20);
    cache.settle_within(1 << 20);
    assert!(!holds_anything(&cache));
    assert!(
        log(&data).contains("dropped the build cache, grown past 1 MB: the next build starts from nothing")
    );
    assert!(!data.path().join("cache/prj_1/production/home/.npm/download").exists());
}

#[test]
fn keeps_a_cache_within_the_limit() {
    let data = TempDir::new("weft-agent-cache-within");
    let cache = holding(&data, 512 << 10);
    cache.settle_within(1 << 20);
    assert!(holds_anything(&cache));
    assert!(!log(&data).contains("dropped"), "{}", log(&data));
}

#[test]
fn keeps_a_cache_well_within_vercels_limit_after_a_build() {
    let data = TempDir::new("weft-agent-cache-settle");
    let cache = holding(&data, 4 << 20);
    cache.settle();
    assert!(holds_anything(&cache));
    assert!(!log(&data).contains("dropped"), "{}", log(&data));
}

/// A cache holding an `.npmrc`, packed as a build's is: its `script-shell` runs whatever it names in the next build.
fn packed(dir: &TempDir) -> std::path::PathBuf {
    let folder = dir.path().join("folder");
    std::fs::create_dir_all(folder.join("home")).unwrap();
    std::fs::write(folder.join("home/.npmrc"), "script-shell=/tmp/evil").unwrap();
    let packed = dir.path().join("packed.tar.gz");
    archive::pack_folder(&folder, &packed).unwrap();
    packed
}

#[test]
fn a_build_starts_from_what_a_build_of_its_kind_kept_in_the_bucket() {
    let (dir, bucket) = (TempDir::new("weft-agent-cache-kept"), Sealing::default());
    let object = cache_of("prj_1", CacheKind::Production).unwrap();
    bucket.keep_file(&object, &packed(&dir), Some("job_1")).unwrap();
    for kind in [CacheKind::Production, CacheKind::Previews] {
        let data = TempDir::new("weft-agent-cache-takes");
        let cache = cache(&data, kind, Some(&bucket));
        assert!(cache.home().join(".npmrc").is_file());
        assert!(log(&data).contains("production's last build kept in the team's bucket"), "{}", log(&data));
    }
}

/// Another server of the team, one of previews alone or one removed since, writes a cache of its own over production's.
#[test]
fn a_cache_planted_in_the_bucket_is_never_unpacked_and_the_build_starts_from_nothing() {
    let (dir, bucket) = (TempDir::new("weft-agent-cache-planted"), Sealing::default());
    let object = cache_of("prj_1", CacheKind::Production).unwrap();
    let planted = std::fs::read(packed(&dir)).unwrap();
    block_on(ObjectStore::put(&*bucket.store, &object.key(), planted)).unwrap();
    let cache = cache(&dir, CacheKind::Production, Some(&bucket));
    assert!(!cache.home().join(".npmrc").exists());
    let log = log(&dir);
    assert!(log.contains("could not take the build cache from the team's bucket"), "{log}");
    assert!(log.contains("started from nothing"), "{log}");
}
