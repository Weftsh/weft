//! The `BuildCache` contract: `weft_testkit::build_cache_contract!(make())`, where `make()` gives a cache that
//! keeps nothing yet, and anything that must live as long as it (its folder).

use std::os::unix::fs::symlink;
use std::path::Path;

use weft_ports::{BuildCache, BuildCacheError};

use crate::TempDir;

const CACHE: &str = "app/.next/cache";

fn write(checkout: &Path, path: &str, text: &str) {
    let file = checkout.join(path);
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(file, text).unwrap();
}

fn read(checkout: &Path, path: &str) -> Option<String> {
    std::fs::read_to_string(checkout.join(path)).ok()
}

pub fn gives_every_build_the_same_home(cache: &impl BuildCache) {
    assert_eq!(cache.home(), cache.home());
    assert!(cache.home().is_absolute());
}

pub fn puts_back_what_the_last_build_kept(cache: &impl BuildCache) {
    let first = TempDir::new("cache-first");
    write(first.path(), "app/.next/cache/webpack/chunk.pack", "compiled");
    write(first.path(), "app/.next/cache/images/a.webp", "resized");
    cache.keep(first.path(), CACHE).unwrap();
    let next = TempDir::new("cache-next");
    assert_eq!(cache.restore(next.path(), CACHE), Ok(true));
    assert_eq!(read(next.path(), "app/.next/cache/webpack/chunk.pack").as_deref(), Some("compiled"));
    assert_eq!(read(next.path(), "app/.next/cache/images/a.webp").as_deref(), Some("resized"));
}

pub fn puts_back_nothing_when_nothing_was_kept(cache: &impl BuildCache) {
    let checkout = TempDir::new("cache-none");
    write(checkout.path(), "app/.next/cache/committed.txt", "from the repository");
    assert_eq!(cache.restore(checkout.path(), CACHE), Ok(false));
    assert_eq!(
        read(checkout.path(), "app/.next/cache/committed.txt").as_deref(),
        Some("from the repository")
    );
}

pub fn puts_back_in_place_of_what_the_checkout_has(cache: &impl BuildCache) {
    let first = TempDir::new("cache-kept");
    write(first.path(), "app/.next/cache/kept.txt", "kept");
    cache.keep(first.path(), CACHE).unwrap();
    let next = TempDir::new("cache-stale");
    write(next.path(), "app/.next/cache/stale.txt", "stale");
    assert_eq!(cache.restore(next.path(), CACHE), Ok(true));
    assert_eq!(read(next.path(), "app/.next/cache/kept.txt").as_deref(), Some("kept"));
    assert_eq!(read(next.path(), "app/.next/cache/stale.txt"), None);
}

pub fn keeps_the_last_build_in_place_of_the_one_before(cache: &impl BuildCache) {
    let first = TempDir::new("cache-one");
    write(first.path(), "app/.next/cache/one.txt", "one");
    cache.keep(first.path(), CACHE).unwrap();
    let second = TempDir::new("cache-two");
    write(second.path(), "app/.next/cache/two.txt", "two");
    cache.keep(second.path(), CACHE).unwrap();
    let next = TempDir::new("cache-three");
    cache.restore(next.path(), CACHE).unwrap();
    assert_eq!(read(next.path(), "app/.next/cache/two.txt").as_deref(), Some("two"));
    assert_eq!(read(next.path(), "app/.next/cache/one.txt"), None);
}

pub fn keeps_what_it_had_when_a_build_leaves_none(cache: &impl BuildCache) {
    let first = TempDir::new("cache-had");
    write(first.path(), "app/.next/cache/had.txt", "had");
    cache.keep(first.path(), CACHE).unwrap();
    let empty = TempDir::new("cache-left-none");
    cache.keep(empty.path(), CACHE).unwrap();
    let next = TempDir::new("cache-after-none");
    assert_eq!(cache.restore(next.path(), CACHE), Ok(true));
    assert_eq!(read(next.path(), "app/.next/cache/had.txt").as_deref(), Some("had"));
}

/// A link inside the cache is kept and put back as the link: what it points to is never read.
pub fn keeps_a_link_inside_as_the_link(cache: &impl BuildCache) {
    let secret = TempDir::new("cache-secret");
    std::fs::write(secret.path().join("key"), "not for the cache").unwrap();
    let first = TempDir::new("cache-link-in");
    write(first.path(), "app/.next/cache/plain.txt", "plain");
    symlink(secret.path().join("key"), first.path().join("app/.next/cache/key")).unwrap();
    cache.keep(first.path(), CACHE).unwrap();
    std::fs::remove_file(secret.path().join("key")).unwrap();
    let next = TempDir::new("cache-link-out");
    cache.restore(next.path(), CACHE).unwrap();
    let link = next.path().join("app/.next/cache/key");
    assert!(std::fs::symlink_metadata(&link).unwrap().file_type().is_symlink());
    assert_eq!(std::fs::read_link(&link).unwrap(), secret.path().join("key"));
}

/// A repository can commit `.next` as a link to anywhere: nothing is written through it or read through it.
pub fn neither_writes_nor_reads_through_a_link_on_the_way(cache: &impl BuildCache) {
    let first = TempDir::new("cache-before-link");
    write(first.path(), "app/.next/cache/kept.txt", "kept");
    cache.keep(first.path(), CACHE).unwrap();
    let elsewhere = TempDir::new("cache-elsewhere");
    std::fs::create_dir_all(elsewhere.path().join("cache")).unwrap();
    std::fs::write(elsewhere.path().join("cache/private.txt"), "private").unwrap();
    let linked = TempDir::new("cache-linked");
    std::fs::create_dir_all(linked.path().join("app")).unwrap();
    symlink(elsewhere.path(), linked.path().join("app/.next")).unwrap();
    assert!(matches!(cache.restore(linked.path(), CACHE), Err(BuildCacheError::Link(_))));
    assert!(!elsewhere.path().join("cache/kept.txt").exists());
    assert!(matches!(cache.keep(linked.path(), CACHE), Err(BuildCacheError::Link(_))));
    let next = TempDir::new("cache-after-link");
    cache.restore(next.path(), CACHE).unwrap();
    assert_eq!(read(next.path(), "app/.next/cache/kept.txt").as_deref(), Some("kept"));
    assert_eq!(read(next.path(), "app/.next/cache/private.txt"), None);
}

pub fn refuses_a_path_outside_the_checkout(cache: &impl BuildCache) {
    let checkout = TempDir::new("cache-outside");
    for path in ["../cache", "/etc", "app/../../cache", ""] {
        assert!(matches!(cache.restore(checkout.path(), path), Err(BuildCacheError::Path(_))), "{path}");
        assert!(matches!(cache.keep(checkout.path(), path), Err(BuildCacheError::Path(_))), "{path}");
    }
}

#[macro_export]
macro_rules! build_cache_contract {
    ($make:expr) => {
        mod build_cache_contract {
            #[allow(unused_imports)]
            use super::*;

            $crate::__build_cache_cases!($make;
                gives_every_build_the_same_home,
                puts_back_what_the_last_build_kept,
                puts_back_nothing_when_nothing_was_kept,
                puts_back_in_place_of_what_the_checkout_has,
                keeps_the_last_build_in_place_of_the_one_before,
                keeps_what_it_had_when_a_build_leaves_none,
                keeps_a_link_inside_as_the_link,
                neither_writes_nor_reads_through_a_link_on_the_way,
                refuses_a_path_outside_the_checkout
            );
        }
    };
}

#[doc(hidden)]
#[macro_export]
macro_rules! __build_cache_cases {
    ($make:expr; $($case:ident),+) => {
        $(
            #[test]
            fn $case() {
                let (cache, _guard) = $make;
                $crate::build_cache::$case(&cache);
            }
        )+
    };
}
