//! Pruning buildah's store, against real buildah and stores of each test's own. The shared base is Alpine from
//! ECR's Docker Hub mirror (`public.ecr.aws/...`), so unauthenticated docker.io rate limits do not fail the suite.

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use weft_ports::{ImageBuild, ImageBuilder};
use weft_testkit::TempDir;

use super::Buildah;

/// A store of its own, and buildah run against it through a wrapper, as the adapter runs `buildah`.
struct Store {
    dir: TempDir,
    buildah: Buildah,
}

impl Store {
    fn new() -> Self {
        let dir = TempDir::new("buildah-prune");
        let wrapper = dir.path().join("buildah");
        let root = dir.path().join("store");
        let runroot = dir.path().join("run");
        std::fs::write(
            &wrapper,
            format!(
                "#!/bin/sh\nexec buildah --root '{}' --runroot '{}' \"$@\"\n",
                root.display(),
                runroot.display()
            ),
        )
        .unwrap();
        std::fs::set_permissions(&wrapper, std::fs::Permissions::from_mode(0o755)).unwrap();
        // ECR's Docker Hub mirror: unauthenticated docker.io pulls hit rate limits in this sandbox.
        let base = "public.ecr.aws/docker/library/alpine:3.20";
        let pulled = Command::new(&wrapper).args(["pull", base]).output().unwrap();
        assert!(pulled.status.success(), "{}", String::from_utf8_lossy(&pulled.stderr));
        // The base every Dockerfile here starts from, named, as a pulled base image is.
        let context = dir.path().join("base");
        std::fs::create_dir_all(&context).unwrap();
        std::fs::write(context.join("Dockerfile"), format!("FROM {base}\nCOPY base /base\n")).unwrap();
        std::fs::write(context.join("base"), "base").unwrap();
        let out =
            Command::new(&wrapper).args(["build", "--tag", "localhost/base"]).arg(&context).output().unwrap();
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        Self { dir, buildah: Buildah::at(wrapper) }
    }

    fn path(&self) -> &Path {
        self.dir.path()
    }

    /// Builds `tag` from a Dockerfile that copies `version`, so each version is a new image; 99 sleeps 6 seconds
    /// meanwhile, and 98 sleeps 6 seconds with a timeout of 2, so it is stopped under way.
    fn build(&self, tag: &str, version: u32) -> Result<(), String> {
        let context = self.path().join(format!("ctx-{tag}"));
        std::fs::create_dir_all(&context).unwrap();
        let slow = if version >= 98 { "RUN sleep 6\n" } else { "" };
        std::fs::write(
            context.join("Dockerfile"),
            format!("FROM localhost/base\nCOPY v{version} /v{version}\n{slow}"),
        )
        .unwrap();
        std::fs::write(context.join(format!("v{version}")), "v".repeat(200_000)).unwrap();
        let rootfs = self.path().join(format!("root-{tag}-{version}-{}", super::run::nanos()));
        let build = ImageBuild {
            context: &context,
            dockerfile: "Dockerfile",
            tag,
            args: &[],
            rootfs: &rootfs,
            timeout: Duration::from_secs(if version == 98 { 2 } else { 120 }),
            output: Some(&context.join(format!("log-{version}"))),
        };
        let log = context.join(format!("log-{version}"));
        self.buildah
            .build(&build)
            .map(|_| ())
            .map_err(|e| format!("{e}\n{}", std::fs::read_to_string(&log).unwrap_or_default()))
    }

    fn buildah(&self, args: &[&str]) -> String {
        let out = Command::new(self.path().join("buildah")).args(args).output().unwrap();
        String::from_utf8_lossy(&out.stdout).into_owned()
    }

    /// Every image in the store, as `<id> <names>`, intermediates included.
    fn images(&self) -> Vec<(String, String)> {
        self.buildah(&["images", "--all", "--format", "{{.ID}} {{.Name}}"])
            .lines()
            .filter_map(|line| {
                line.split_once(' ').map(|(id, names)| (id.to_owned(), names.trim().to_owned()))
            })
            .collect()
    }

    fn unnamed(&self) -> usize {
        self.images().iter().filter(|(_, names)| names.contains("<none>") || names.is_empty()).count()
    }

    fn named(&self, name: &str) -> bool {
        self.images()
            .iter()
            .any(|(_, names)| names.split(',').any(|n| n.trim() == name.trim_end_matches(":latest")))
    }

    fn containers(&self) -> usize {
        self.buildah(&["containers", "--quiet", "--noheading"])
            .lines()
            .filter(|l| !l.trim().is_empty())
            .count()
    }

    fn wrapper(&self) -> PathBuf {
        self.path().join("buildah")
    }
}

fn real_buildah() {
    assert!(
        Buildah::default().available(),
        "these tests need buildah: `apt install buildah` (decision 0077)"
    );
}

#[test]
fn a_build_leaves_no_image_of_the_build_before_and_keeps_the_project_and_its_base() {
    real_buildah();
    let store = Store::new();
    for version in 1..=4 {
        store.build("localhost/weft-shop", version).unwrap();
    }
    store.build("localhost/weft-other", 1).unwrap();
    assert!(store.named("localhost/weft-shop:latest"), "{:?}", store.images());
    assert!(store.named("localhost/weft-other:latest"), "{:?}", store.images());
    assert!(store.named("localhost/base:latest"), "the base image stays named: {:?}", store.images());
    // Only the intermediate layers the named images are built on may be unnamed.
    let unnamed = store.unnamed();
    assert!(unnamed <= 2, "earlier builds left {unnamed} unnamed images: {:?}", store.images());
    // The next build still starts from its base, which was kept.
    store.build("localhost/weft-shop", 5).unwrap();
}

#[test]
fn pruning_removes_what_earlier_builds_left_and_keeps_named_images_and_their_layers() {
    real_buildah();
    let store = Store::new();
    // Builds as an older agent made them, with nothing pruned after.
    for version in 1..=3 {
        let context = store.path().join("ctx-old");
        std::fs::create_dir_all(&context).unwrap();
        std::fs::write(
            context.join("Dockerfile"),
            format!("FROM localhost/base\nCOPY o{version} /o{version}\n"),
        )
        .unwrap();
        std::fs::write(context.join(format!("o{version}")), "o".repeat(200_000)).unwrap();
        let out = Command::new(store.wrapper())
            .args(["build", "--layers", "--tag", "localhost/weft-old"])
            .arg(&context)
            .output()
            .unwrap();
        assert!(out.status.success());
    }
    assert!(store.unnamed() >= 2, "{:?}", store.images());
    let before = store.images();
    // Nothing is pruned while another test's build is under way in this process: pruned once none is.
    let started = std::time::Instant::now();
    while store.unnamed() >= 2 && started.elapsed() < Duration::from_secs(120) {
        store.buildah.prune_unused();
        std::thread::sleep(Duration::from_millis(200));
    }
    assert!(store.named("localhost/weft-old:latest"), "{:?} -> {:?}", before, store.images());
    assert!(store.named("localhost/base:latest"), "{:?}", store.images());
    let unnamed: Vec<_> =
        store.images().into_iter().filter(|(_, n)| n.contains("<none>") || n.is_empty()).collect();
    assert!(unnamed.len() <= 1, "{:?}", store.images());
    // Pruning again changes nothing.
    let kept = store.images();
    store.buildah.prune_unused();
    assert_eq!(store.images(), kept);
}

#[test]
fn a_build_under_way_keeps_its_working_containers_and_finishes_while_the_store_is_pruned() {
    real_buildah();
    let store = std::sync::Arc::new(Store::new());
    store.build("localhost/weft-slow", 1).unwrap();
    let began = std::time::Instant::now();
    let building = {
        let store = std::sync::Arc::clone(&store);
        std::thread::spawn(move || store.build("localhost/weft-slow", 99).map(|()| began.elapsed()))
    };
    let started = std::time::Instant::now();
    while store.containers() == 0 && started.elapsed() < Duration::from_secs(30) {
        std::thread::sleep(Duration::from_millis(100));
    }
    assert!(store.containers() > 0, "the slow build has a working container");
    for _ in 0..5 {
        store.buildah.prune_unused();
        std::thread::sleep(Duration::from_millis(300));
    }
    assert!(
        store.containers() > 0,
        "pruning left the build under way its working containers; finished already: {} after {:?}; containers: {}",
        building.is_finished(),
        began.elapsed(),
        store.buildah(&["containers"])
    );
    let finished = building.join().unwrap();
    let log =
        std::fs::read_to_string(store.path().join("ctx-localhost/weft-slow/log-99")).unwrap_or_default();
    assert!(finished.is_ok(), "{finished:?}\n{log}");
    assert!(store.containers() > 0 || finished.is_ok(), "{finished:?}");
    assert_eq!(store.containers(), 0, "finished: {finished:?}");
}

#[test]
fn a_working_container_a_stopped_build_left_is_removed_once_no_build_is_under_way() {
    real_buildah();
    let store = Store::new();
    // A working container as a build stopped with the agent leaves it.
    let out = Command::new(store.wrapper()).args(["from", "localhost/base"]).output().unwrap();
    assert!(out.status.success());
    assert_eq!(store.containers(), 1);
    // Other tests build in this process meanwhile, and a container is only removed while none is under way.
    let started = std::time::Instant::now();
    while store.containers() > 0 && started.elapsed() < Duration::from_secs(120) {
        store.buildah.prune_unused();
        std::thread::sleep(Duration::from_millis(200));
    }
    assert_eq!(store.containers(), 0);
    assert!(store.named("localhost/base:latest"));
}

#[test]
fn a_build_stopped_at_its_timeout_leaves_no_working_container_and_still_says_it_timed_out() {
    real_buildah();
    let store = Store::new();
    store.build("localhost/weft-shop", 1).unwrap();
    let stopped = store.build("localhost/weft-stopped", 98).unwrap_err();
    assert!(stopped.contains("longer than 2 seconds"), "{stopped}");
    // Other tests build in this process meanwhile, and a container is only removed while none is under way.
    let started = std::time::Instant::now();
    while store.containers() > 0 && started.elapsed() < Duration::from_secs(120) {
        store.buildah.prune_unused();
        std::thread::sleep(Duration::from_millis(200));
    }
    assert_eq!(store.containers(), 0, "the stopped build's working containers went");
    assert!(store.named("localhost/weft-shop:latest"));
    assert!(store.named("localhost/base:latest"));
    store.build("localhost/weft-shop", 2).expect("builds as before");
}

#[test]
fn buildah_missing_or_failing_never_fails_a_prune_or_a_build() {
    let missing = Buildah::at(PathBuf::from("/nonexistent/buildah"));
    missing.prune_unused();
    let dir = TempDir::new("buildah-prune-failing");
    let failing = dir.path().join("buildah");
    std::fs::write(&failing, "#!/bin/sh\necho 'storage is broken' >&2\nexit 125\n").unwrap();
    std::fs::set_permissions(&failing, std::fs::Permissions::from_mode(0o755)).unwrap();
    Buildah::at(failing).prune_unused();
    real_buildah();
    let store = Store::new();
    store.build("localhost/weft-shop", 1).expect("builds as before");
}
