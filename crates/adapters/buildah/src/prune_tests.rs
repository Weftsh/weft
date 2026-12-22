//! Pruning buildah's stores, against real buildah and stores of each test's own.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

use weft_domain::build_cache::{CacheKind, ImageCache};
use weft_ports::{ImageBuildError, ImageBuilder};

use super::store::UNUSED_FOR;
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
        let started = Instant::now();
        while containers(&own) == 0 && started.elapsed() < Duration::from_secs(30) {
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
