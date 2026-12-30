//! Pruning buildah's stores, against real buildah and stores of each test's own.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::time::{Duration, SystemTime};

use weft_domain::build_cache::{CacheKind, ImageCache};
use weft_ports::{ImageBuildError, ImageBuilder};
use weft_testkit::time_that_ran;

use super::run::Limit;
use super::store::{Store, UNUSED_FOR};
use super::testing::{Built, Own, SHOP, With, script};

/// The project's production, built from a Dockerfile that copies `version`, so each version is a new image, and then
/// runs `step`.
fn build(own: &Own, version: u32, step: &str, timeout: Duration) -> Built {
    let text = format!("FROM localhost/base\nCOPY v /v{version}\n{step}\n");
    let checkout =
        own.checkout("shop", &[("Dockerfile", &text), ("v", &version.to_string().repeat(100_000))]);
    own.build_as(&checkout, With { timeout, ..With::default() })
}

const LONG: Duration = Duration::from_secs(120);

/// Every image in the store a build changes, as `<id> <names>`, intermediates included.
fn images(own: &Own) -> Vec<(String, String)> {
    own.run(SHOP, &["images", "--all", "--format", "{{.ID}} {{.Name}}"])
        .lines()
        .filter_map(|line| line.split_once(' ').map(|(id, names)| (id.to_owned(), names.trim().to_owned())))
        .collect()
}

fn unnamed(own: &Own) -> usize {
    images(own).iter().filter(|(_, names)| names.contains("<none>") || names.is_empty()).count()
}

fn named(own: &Own, name: &str) -> bool {
    images(own).iter().any(|(_, names)| names.split(',').any(|n| n.trim() == name))
}

fn containers(own: &Own) -> usize {
    let list = own.run(SHOP, &["containers", "--quiet", "--noheading"]);
    list.lines().filter(|line| !line.trim().is_empty()).count()
}

/// Whether a process here was started with `argument`.
fn runs_with(argument: &str) -> bool {
    let processes = std::fs::read_dir("/proc").unwrap().flatten();
    processes
        .filter_map(|process| std::fs::read(process.path().join("cmdline")).ok())
        .any(|line| line.split(|byte| *byte == 0).any(|word| word == argument.as_bytes()))
}

#[test]
fn a_build_leaves_no_image_of_the_build_before_and_keeps_the_project_and_its_base() {
    let own = Own::new("prune").with_base();
    for version in 1..=3 {
        build(&own, version, "", LONG).config.unwrap();
    }
    assert!(named(&own, "localhost/weft-prj_shop"), "{:?}", images(&own));
    assert!(named(&own, "localhost/base"), "the base image stays named: {:?}", images(&own));
    // Only the intermediate layers the named images are built on may be unnamed.
    assert!(unnamed(&own) <= 2, "earlier builds left unnamed images: {:?}", images(&own));
    // The next build still starts from its base, which was kept.
    build(&own, 4, "", LONG).config.unwrap();
}

#[test]
fn pruning_removes_what_earlier_builds_left_and_keeps_named_images_and_their_layers() {
    let own = Own::new("prune-old").with_base();
    // Builds under way together, which none of them prunes after: another holds the store.
    let another = own.store(SHOP).building().unwrap();
    for version in 1..=3 {
        build(&own, version, "", LONG).config.unwrap();
    }
    assert!(unnamed(&own) >= 2, "{:?}", images(&own));
    drop(another);
    own.buildah.prune_unused();
    assert!(named(&own, "localhost/weft-prj_shop") && named(&own, "localhost/base"), "{:?}", images(&own));
    assert!(unnamed(&own) <= 1, "{:?}", images(&own));
    // Pruning again changes nothing, and with no build since it is not even asked for.
    let kept = images(&own);
    own.buildah.prune_unused();
    assert_eq!(images(&own), kept);
    assert!(!own.store(SHOP).unpruned());
}

#[test]
fn a_build_under_way_keeps_its_working_containers_and_finishes_while_the_store_is_pruned() {
    let own = Own::new("prune-slow").with_base();
    std::thread::scope(|threads| {
        let building = threads.spawn(|| build(&own, 1, "RUN sleep 1.5", LONG));
        let limit = time_that_ran::Limit::of(Duration::from_secs(30));
        while containers(&own) == 0 && !limit.is_over() {
            std::thread::sleep(Duration::from_millis(20));
        }
        own.buildah.prune_unused();
        assert!(building.is_finished() || containers(&own) > 0, "pruning took its working container");
        let built = building.join().unwrap();
        assert!(built.config.is_ok(), "{built:?}");
    });
    assert_eq!(containers(&own), 0);
}

#[test]
fn a_working_container_a_stopped_build_left_is_removed_once_no_build_is_under_way() {
    let own = Own::new("prune-left").with_base();
    // A working container, and what buildah was fetching, as a build stopped with the agent leaves them.
    drop(own.store(SHOP).building().unwrap());
    own.run(SHOP, &["from", "localhost/base"]);
    let fetching = own.store(SHOP).tmp().join("container_images_storage1");
    std::fs::create_dir(&fetching).unwrap();
    assert_eq!(containers(&own), 1);
    own.buildah.prune_unused();
    assert_eq!(containers(&own), 0);
    assert!(!fetching.exists());
    assert!(named(&own, "localhost/base"));
}

/// Stopped whole: a step that left its session and its process group, which is all that was ever stopped, ran on.
#[test]
fn a_build_stopped_at_its_timeout_leaves_nothing_running_and_no_working_container() {
    let own = Own::new("prune-timeout").with_base();
    let forever = format!("7391.{}", std::process::id());
    let step = format!("RUN setsid sleep {forever} & sleep {forever}");
    // Given longer where the machine is too busy to have reached the step in that.
    let reached = [1, 4, 16, 64].into_iter().any(|seconds| {
        let stopped = build(&own, 1, &step, Duration::from_secs(seconds));
        let Err(ImageBuildError::TimedOut { seconds: after, said }) = stopped.config else {
            panic!("{:?}: {}", stopped.config, stopped.log)
        };
        let reached = stopped.log.contains("RUN setsid");
        assert_eq!((after, said.contains("RUN setsid")), (seconds, reached), "{said}\n{}", stopped.log);
        reached
    });
    assert!(reached, "never came to its step");
    assert!(!runs_with(&forever), "the step it was stopped in runs on");
    assert_eq!(containers(&own), 0, "the stopped build's working containers went");
    build(&own, 2, "", LONG).config.expect("builds as before");
}

/// What a step makes as its image's own user belongs to a user the agent's stands in for, and goes all the same.
#[test]
fn a_store_no_build_has_used_for_a_month_goes_whole() {
    let own = Own::new("prune-unused").with_base();
    let step = "RUN --mount=type=cache,target=/npm,uid=1000 echo >/npm/a";
    build(&own, 1, step, LONG).config.unwrap();
    let store = own.store(SHOP);
    last_used(&store, UNUSED_FOR - Duration::from_secs(60));
    own.buildah.prune_unused();
    assert!(named(&own, "localhost/weft-prj_shop"));
    let building = store.building().unwrap();
    last_used(&store, UNUSED_FOR + Duration::from_secs(60));
    own.buildah.prune_unused();
    assert!(store.dir().exists(), "never while a build uses it");
    drop(building);
    own.buildah.prune_unused();
    assert!(!store.dir().exists());
    build(&own, 2, "", LONG).config.expect("starts afresh, from the base image that was kept");
}

/// `store` as though no build had used it for `ago`.
fn last_used(store: &Store, ago: Duration) {
    let lock = std::fs::File::options().write(true).open(format!("{}.lock", store.dir().display()));
    lock.unwrap().set_modified(SystemTime::now() - ago).unwrap();
}

/// A builder that has built the shop from `localhost/base`, and the store of a base image that nothing is made from.
fn with_an_unread_base(what: &str) -> (Own, Store) {
    let own = Own::new(what).with_base();
    build(&own, 1, "", LONG).config.unwrap();
    let left = own.buildah.stores.base("node:20").unwrap();
    std::fs::write(left.pulled(), "").unwrap();
    drop(left.building().unwrap());
    (own, left)
}

#[test]
fn a_base_image_goes_once_no_build_has_used_it_for_a_month_and_no_projects_store_reads_it() {
    let (own, left) = with_an_unread_base("prune-base");
    let read = own.buildah.stores.base("localhost/base").unwrap();
    own.buildah.prune_unused();
    assert!(left.dir().exists(), "the next build that names it pulls nothing");
    for base in [&left, &read] {
        drop(base.building().unwrap());
        last_used(base, UNUSED_FOR + Duration::from_secs(60));
    }
    let building = left.building().unwrap();
    last_used(&left, UNUSED_FOR + Duration::from_secs(60));
    own.buildah.prune_unused();
    assert!(left.dir().exists(), "never while a build uses it");
    drop(building);
    own.buildah.prune_unused();
    assert!(!left.dir().exists());
    assert!(read.dir().exists(), "what the shop's builds left is made from it");
    build(&own, 2, "", LONG).config.expect("builds as before");
    // With the project's own store goes the last that read it.
    for store in [&own.store(SHOP), &read] {
        last_used(store, UNUSED_FOR + Duration::from_secs(60));
    }
    own.buildah.prune_unused();
    assert!(!own.data().join("image-builds/prj_shop.production").exists() && !read.dir().exists());
}

#[test]
fn a_base_image_nothing_reads_goes_sooner_where_the_disk_is_short_and_no_more_than_that_takes() {
    let (own, left) = with_an_unread_base("prune-room");
    let older = own.buildah.stores.base("node:18").unwrap();
    drop(older.building().unwrap());
    last_used(&older, Duration::from_secs(60));
    assert!(!own.buildah.make_room(&|| true));
    assert!(own.buildah.make_room(&|| !older.dir().exists()));
    assert!(left.dir().exists(), "there was room once the one unused longest was gone");
    let building = left.building().unwrap();
    assert!(!own.buildah.make_room(&|| false), "a build uses it");
    drop(building);
    assert!(own.buildah.make_room(&|| false) && !left.dir().exists());
    assert!(!own.buildah.make_room(&|| false), "what the shop's builds left is made from the other");
    build(&own, 2, "", LONG).config.expect("builds as before");
}

/// `NotedIsThere` of `specs/tla/ImageStores.tla`, held to the code: a prune that looks who reads a base image before it
/// has its store alone, or a build that lets go of that store before it notes that it reads it, loses it here.
#[test]
fn a_base_image_a_build_noted_is_there_until_it_ends_however_often_the_disk_is_short() {
    let own = Own::with_program("prune-race", |_| PathBuf::from("/nonexistent/buildah"));
    let (store, log) = (own.store(SHOP), own.dir.path().join("log"));
    let base = own.buildah.stores.base("node:22").unwrap();
    let (over, noted) = (AtomicBool::new(false), AtomicU32::new(0));
    std::thread::scope(|threads| {
        for _ in 0..2 {
            threads.spawn(|| {
                while !over.load(Ordering::Relaxed) {
                    own.buildah.make_room(&|| false);
                }
            });
        }
        let building = threads.spawn(|| {
            let racing = time_that_ran::Limit::of(Duration::from_secs(4));
            let limit = time_that_ran::Limit::of(Duration::from_secs(60));
            // On past the race where no build came to note it yet: a machine that stood still may have used all of it up.
            while !racing.is_over() || (noted.load(Ordering::Relaxed) == 0 && !limit.is_over()) {
                let building = store.building().unwrap();
                // As the build before it left it: pulled, and read by no project's store.
                let pulled = base.building().unwrap();
                std::fs::write(base.pulled(), "").unwrap();
                drop(pulled);
                // Where a prune came first it is asked for again, and not had: there is no buildah here.
                let _ = own.buildah.pull(&store, "node:22", &Limit::from_now(LONG), &log);
                if store.dir().join("bases/node=22").exists() {
                    std::thread::yield_now();
                    assert!(base.pulled().exists(), "removed from under the build that noted it");
                    noted.fetch_add(1, Ordering::Relaxed);
                }
                drop(building);
                // As a build's own prune, but not passed over for the others: the next one is to find it unread.
                let alone = std::iter::repeat_with(|| store.alone()).flatten().next().unwrap();
                store.leaves(&base, &alone);
            }
        });
        let ended = building.join();
        over.store(true, Ordering::Relaxed);
        ended.unwrap();
    });
    assert!(noted.into_inner() > 0, "no build came to note it");
}

/// The agent stopped as it removes a store, once it has set it aside.
#[test]
fn what_a_removal_cut_short_leaves_is_no_store_and_goes_the_next_time() {
    let (own, left) = with_an_unread_base("prune-cut");
    let aside = own.buildah.stores.set_aside(left.dir()).unwrap();
    let another = own.buildah.stores.set_aside(own.store(SHOP).dir()).unwrap();
    assert_eq!(own.buildah.stores.left_aside(), [aside, another]);
    assert!(own.buildah.stores.all().is_empty());
    build(&own, 2, "", LONG).config.expect("starts afresh");
    own.buildah.prune_unused();
    assert!(own.buildah.stores.left_aside().is_empty());
}

#[test]
fn buildah_missing_or_failing_never_fails_a_prune_or_a_build() {
    let previews = ImageCache::Project("prj_shop", CacheKind::Previews);
    let failing = |dir: &Path| script(&dir.join("buildah"), "echo 'storage is broken' >&2\nexit 125\n");
    for own in [
        Own::with_program("prune-missing", |_| PathBuf::from("/nonexistent/buildah")),
        Own::with_program("prune-failing", failing),
    ] {
        drop(own.store(previews).building().unwrap());
        own.buildah.prune_unused();
        assert!(own.store(previews).unpruned(), "pruned once it can be");
    }
    let unpruning = "case \"$*\" in --root*' rmi '*|--root*' containers '*) exit 125;; esac";
    let own = Own::wrapped("prune-fails", unpruning);
    let built = own.build(&own.checkout("shop", &[("Dockerfile", "FROM scratch\nCOPY Dockerfile /\n")]));
    built.config.expect("builds all the same");
}
