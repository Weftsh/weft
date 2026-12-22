//! The images builds start from, asked for again: against real buildah and a registry on the loopback behind the wall.

use std::path::PathBuf;
use std::time::Instant;

use super::super::testing::Own;
use super::*;

/// What the registry has.
const BASE: &str = "127.0.0.1:5000/a/base:1";

/// Starts the registry beside each run of buildah that may ask one, in the network it has.
const REGISTRY: &str = r#"case "$*" in *" pull "*|*" build "*)
  registry=${0%/*}/registry; rm -f "$registry/up"
  python3 -I "$registry/registry.py" "$registry" >/dev/null 2>&1 &
  until [ -e "$registry/up" ]; do sleep 0.02; done
  export CONTAINERS_REGISTRIES_CONF="$registry/registries.conf";;
esac"#;

struct Registry {
    own: Own,
    folder: PathBuf,
}

impl Registry {
    fn new(what: &str) -> Self {
        let own = Own::wrapped(what, REGISTRY);
        let registry = Self { folder: own.dir.path().join("registry"), own };
        std::fs::create_dir(&registry.folder).unwrap();
        let insecure = "[[registry]]\nlocation = \"127.0.0.1:5000\"\ninsecure = true\n";
        for (file, text) in [("registry.py", include_str!("registry.py")), ("registries.conf", insecure)] {
            std::fs::write(registry.folder.join(file), text).unwrap();
        }
        registry.has("one", "");
        registry
    }

    /// From now on it has `version`, and answers as `how` says.
    fn has(&self, version: &str, how: &str) {
        std::fs::write(self.folder.join("version"), version).unwrap();
        std::fs::write(self.folder.join("how"), how).unwrap();
        let _ = std::fs::remove_file(self.folder.join("asked"));
    }

    fn was_asked(&self) -> bool {
        self.folder.join("asked").exists()
    }

    fn mark(&self, image: &str) -> PathBuf {
        self.own.data().join("image-builds/base/pulled").join(image.replace('/', "+"))
    }

    /// As if it had last been asked for `BASE` more than a day ago, or by an agent that did not write down when.
    fn a_day_goes_by(&self, written_down: bool) {
        let then = std::time::SystemTime::now() - ASKED_AGAIN;
        let then = then.duration_since(std::time::UNIX_EPOCH).unwrap().as_secs().to_string();
        std::fs::write(self.mark(BASE), if written_down { then } else { String::new() }).unwrap();
    }

    /// What a build of the project starts from, and its log.
    fn builds(&self) -> (String, String) {
        self.builds_from(&format!("FROM {BASE}\nCOPY Dockerfile /\n"))
    }

    fn builds_from(&self, dockerfile: &str) -> (String, String) {
        let built = self.own.build(&self.own.checkout("shop", &[("Dockerfile", dockerfile)]));
        (built.file("version"), built.log)
    }
}

#[test]
fn a_tag_that_moved_reaches_the_first_build_a_day_after_it_was_last_asked_for() {
    let registry = Registry::new("asked-again");
    assert_eq!(registry.builds().0, "one");
    registry.has("two", "");
    assert_eq!(registry.builds().0, "one");
    assert!(!registry.was_asked(), "it was, less than a day ago");
    registry.a_day_goes_by(false);
    let (version, log) = registry.builds();
    assert_eq!(version, "two", "{log}");
    assert!(answered(&log), "buildah says otherwise that the registry answered: {log}");
    registry.has("two", "");
    registry.a_day_goes_by(true);
    let (version, log) = registry.builds();
    assert!(version == "two" && registry.was_asked() && log.contains("Using cache"), "nothing new: {log}");
}

#[test]
fn a_registry_that_does_not_answer_or_refuses_leaves_the_image_there_in_use_and_the_log_says_so() {
    let registry = Registry::new("not-answered");
    registry.builds();
    let log = registry.own.dir.path().join("log");
    let mut own = registry.own.buildah.clone();
    own.patience = Patience { answer: Duration::from_millis(500), newer: Duration::from_secs(2) };
    for how in ["500", "429", "hang", "stall"] {
        registry.has("two", how);
        registry.a_day_goes_by(true);
        let started = Instant::now();
        own.pull(BASE, Duration::from_secs(600), &log).unwrap();
        assert!(started.elapsed() < Duration::from_secs(20), "{how}: {:?}", started.elapsed());
        let said = std::fs::read_to_string(&log).unwrap();
        assert!(said.contains(&format!("building on the {BASE} pulled before")), "{how}: {said}");
        std::fs::remove_file(&log).unwrap();
        own.pull(BASE, Duration::from_secs(600), &log).unwrap();
        assert!(!log.exists(), "{how}: asked for again at once");
    }
    assert_eq!(registry.builds().0, "one");
}

#[test]
fn an_image_named_by_its_digest_is_never_asked_for_again_and_one_registry_is_waited_for_once() {
    let registry = Registry::new("asked-once");
    let log = registry.own.dir.path().join("log");
    let base = registry.own.buildah.stores.base().unwrap();
    let digest = format!("127.0.0.1:5000/a/base@sha256:{}", "a".repeat(64));
    std::fs::write(registry.mark(&digest), "").unwrap();
    registry.own.buildah.pull(&digest, Duration::from_secs(60), &log).unwrap();
    assert!(!log.exists());
    registry.has("one", "hang");
    let two = ["127.0.0.1:5000/a/base:1", "127.0.0.1:5000/b/base:1"].map(str::to_owned);
    two.iter().for_each(|image| std::fs::write(registry.mark(image), "").unwrap());
    let mut own = registry.own.buildah.clone();
    own.patience.answer = Duration::from_millis(500);
    own.bring_in(&two.iter().cloned().collect(), &|| Duration::from_secs(60), &log).unwrap();
    let asked = two.map(|image| Mark::of(&base, &image).asked_ago().is_some());
    assert_eq!(asked, [true, false], "the other one is asked for by the next build");
}

/// buildah pulls those itself, into the project's own store, and writes down nowhere when.
#[test]
fn an_image_only_a_copy_names_is_asked_for_again_too() {
    let registry = Registry::new("asked-copy");
    let copies = format!("FROM scratch\nCOPY --from={BASE} /version /\n");
    assert_eq!(registry.builds_from(&copies).0, "one");
    registry.has("two", "");
    let (version, log) = registry.builds_from(&copies);
    assert_eq!(version, "two", "{log}");
    registry.has("three", "");
    assert_eq!(registry.builds_from(&copies).0, "two");
    assert!(!registry.was_asked(), "it was, less than a day ago");
}
