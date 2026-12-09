use std::sync::OnceLock;

use weft_domain::build_cache::CacheKind;
use weft_ports::BuildCache;
use weft_testkit::TempDir;

use super::ProjectCache;

/// A production build's cache in `data`, made ready, holding `bytes` in its home.
fn holding(data: &TempDir, bytes: usize) -> ProjectCache {
    let cache = ProjectCache {
        project: "prj_1".to_owned(),
        kind: CacheKind::Production,
        folder: data.path().join("cache/prj_1"),
        forced: false,
        bucket: None,
        log: data.path().join("build.log"),
        ready: OnceLock::new(),
    };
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
