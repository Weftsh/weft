//! Pruning buildah's stores, against real buildah and stores of each test's own.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::time::{Instant, SystemTime};

use weft_domain::build_cache::{CacheKind, ImageCache};
use weft_ports::{ImageBuildError, ImageBuilder};

use super::super::testing::{Built, Own, SHOP, With, script};
use super::*;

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
        let started = Instant::now();
        while containers(&own) == 0 && started.elapsed() < Duration::from_secs(30) {
            std::thread::sleep(Duration::from_millis(20));
        }
        own.buildah.prune_unused();
        assert!(building.is_finished() || containers(&own) > 0, "pruning took its working container");
        let base = own.buildah.stores.base_images().alone();
        assert!(base.is_none() || building.is_finished(), "what it is made of could go from under it");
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
        assert_eq!(stopped.config, Err(ImageBuildError::TimedOut(seconds)), "{}", stopped.log);
        stopped.log.contains("RUN setsid")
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
    let lock = own.data().join("image-builds/prj_shop.production.lock");
    let last = |ago: Duration| {
        std::fs::File::options().write(true).open(&lock).unwrap().set_modified(SystemTime::now() - ago)
    };
    last(UNUSED_FOR - Duration::from_secs(60)).unwrap();
    own.buildah.prune_unused();
    assert!(named(&own, "localhost/weft-prj_shop"));
    last(UNUSED_FOR + Duration::from_secs(60)).unwrap();
    let building = store.building().unwrap();
    last(UNUSED_FOR + Duration::from_secs(60)).unwrap();
    own.buildah.prune_unused();
    assert!(store.dir().exists(), "never while a build uses it");
    drop(building);
    own.buildah.prune_unused();
    assert!(!store.dir().exists());
    build(&own, 2, "", LONG).config.expect("starts afresh, from the base image that was kept");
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

/// What `cache`'s builds keep in a cache mount for the next, `kilobytes` of it, and whether this one found any. The
/// step's user owns it alone.
fn caching(own: &Own, cache: ImageCache<'_>, version: u32, kilobytes: u32) -> Built {
    let bytes = kilobytes * 1024;
    let step = format!(
        "FROM localhost/base\nUSER 1000\nRUN --mount=type=cache,target=/npm,uid=1000,mode=0700 \
         test -e /npm/kept && echo warm {version} || echo cold {version}; printf %{bytes}s >/npm/kept\n"
    );
    own.build_as(&own.checkout("shop", &[("Dockerfile", &step)]), With { cache, ..With::default() })
}

#[test]
fn cache_mounts_grown_past_what_a_build_cache_may_hold_are_dropped_and_the_log_says_so() {
    let mut own = Own::new("prune-caches").with_base();
    own.buildah.caches_hold = 1 << 20;
    let dropped = "dropped the cache mounts, grown past 1 MB: the next build starts with them empty\n";
    let built = caching(&own, SHOP, 1, 512);
    assert!(built.config.is_ok() && built.log.contains("cold 1\n"), "{}", built.log);
    assert!(!built.log.contains("dropped"), "within it, they stay: {}", built.log);
    let built = caching(&own, SHOP, 2, 2_048);
    assert!(built.log.contains("warm 2\n") && built.log.ends_with(dropped), "{}", built.log);
    assert_eq!(own.store(SHOP).cache_mounts(), [] as [PathBuf; 0]);
    let built = caching(&own, SHOP, 3, 1);
    assert!(built.config.is_ok() && built.log.contains("cold 3\n"), "{}", built.log);
}

#[test]
fn stores_go_whole_until_there_is_room_the_longest_unused_first_and_the_base_images_last() {
    let own = Own::new("room").with_base();
    let previews = ImageCache::Project("prj_shop", CacheKind::Previews);
    caching(&own, previews, 1, 1).config.unwrap();
    caching(&own, SHOP, 1, 1).config.unwrap();
    let (previews, production) = (own.store(previews), own.store(SHOP));
    let base = own.data().join("image-builds/base");
    let there = || [previews.dir(), production.dir(), &base].map(Path::exists);
    assert!(!own.buildah.make_room(&|| true));
    assert_eq!(there(), [true, true, true]);
    assert!(own.buildah.make_room(&|| !previews.dir().exists()));
    assert_eq!(there(), [false, true, true], "its previews' was used before production's");
    let building = production.building().unwrap();
    assert!(!own.buildah.make_room(&|| false));
    assert_eq!(there(), [false, true, true], "a build uses it, and what stands on the base images");
    drop(building);
    assert!(own.buildah.make_room(&|| false));
    assert_eq!(there(), [false, false, false]);
    own.buildah.prune_unused();
    assert!(!own.buildah.make_room(&|| false), "nothing is left to give up");
    let checkout = own.checkout("shop", &[("Dockerfile", "FROM scratch\nCOPY Dockerfile /\n")]);
    own.build(&checkout).config.expect("builds as before");
}

/// The agent killed as it removes `path`, once the layers of any store there are gone and the list of them is not.
fn killed_among_the_layers(path: &Path) -> std::io::Result<()> {
    for kept in std::fs::read_dir(path.join("store")).into_iter().flatten().flatten() {
        if kept.file_name().to_string_lossy().ends_with("-layers") {
            weft_folders::remove(&kept.path())?;
        }
    }
    panic!("killed as it removes {}", path.display());
}

#[test]
fn what_a_removal_cut_short_leaves_is_nothing_a_build_works_in_and_goes_the_next_time() {
    let mut own = Own::new("cut-short").with_base();
    (own.buildah.caches_hold, own.buildah.removes) = (1, killed_among_the_layers);
    let cut = catch_unwind(AssertUnwindSafe(|| caching(&own, SHOP, 1, 1)));
    assert!(cut.is_err(), "{cut:?}");
    assert_eq!(own.store(SHOP).cache_mounts(), [] as [PathBuf; 0], "half a cache is none");
    for whose in ["the project's", "the base images'"] {
        let cut = catch_unwind(AssertUnwindSafe(|| own.buildah.make_room(&|| false)));
        assert!(cut.is_err(), "{whose}: {cut:?}");
    }
    own.buildah.removes = weft_folders::remove;
    let built = own.build(&own.checkout("shop", &[("Dockerfile", "FROM scratch\nCOPY Dockerfile /\n")]));
    assert!(built.config.is_ok(), "{built:?}");
    assert_eq!(own.buildah.stores.left_aside().len(), 3);
    own.buildah.prune_unused();
    assert_eq!(own.buildah.stores.left_aside(), [] as [PathBuf; 0]);
}

#[test]
fn a_command_that_takes_too_long_is_stopped_with_all_it_started() {
    let forever = format!("7392.{}", std::process::id());
    let mut slow = Command::new("sh");
    slow.args(["-c", &format!("sleep {forever} & wait")]);
    assert!(run_within(slow, Duration::from_millis(200)).is_err());
    let started = Instant::now();
    while runs_with(&forever) {
        assert!(started.elapsed() < Duration::from_secs(10), "it runs on");
        std::thread::sleep(Duration::from_millis(10));
    }
}
