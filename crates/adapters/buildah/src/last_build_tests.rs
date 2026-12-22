//! What stays of a project's last build, against real buildah and stores of each test's own.

use weft_testkit::TempDir;

use super::super::testing::{Own, SHOP};
use super::*;

/// Installs `package` in a stage of its own, says so as no line of it does, and ends that stage with `last`.
fn dockerfile(last: &str) -> String {
    format!(
        "FROM localhost/base AS deps\nCOPY package /modules\nRUN echo 1 > /done; echo in\"\"stalled\n{last}\n\
         FROM localhost/base\nCOPY --from=deps /modules /modules\nCOPY src /src\n"
    )
}

/// The project as it stands, built: what the log says, and whether its first stage's install ran.
struct Shop {
    own: Own,
    dockerfile: String,
}

impl Shop {
    fn new(what: &str) -> Self {
        Self { own: Own::new(what).with_base(), dockerfile: dockerfile("ENV A=1") }
    }

    fn installs(&self, package: &str, src: &str) -> (bool, String) {
        let files = [("Dockerfile", self.dockerfile.as_str()), ("package", package), ("src", src)];
        let built = self.own.build(&self.own.checkout("shop", &files));
        if built.config.is_ok() {
            assert_eq!((built.file("modules"), built.file("src")), (package.to_owned(), src.to_owned()));
        }
        (built.log.lines().any(|line| line == "installed"), built.log)
    }

    fn holds(&self) -> usize {
        Index::of(&self.own.store(SHOP)).unwrap().images.len()
    }
}

#[test]
fn an_earlier_stage_that_did_not_change_is_not_run_again_and_what_older_builds_left_goes() {
    let mut shop = Shop::new("stages");
    assert!(shop.installs("one", "a").0);
    let held = shop.holds();
    let (installed, log) = shop.installs("one", "b");
    assert!(!installed && log.contains("Using cache"), "{log}");
    assert_eq!(shop.holds(), held, "the build before's last step");
    assert!(shop.installs("two", "b").0);
    assert_eq!(shop.holds(), held, "the build before's install");
    shop.own.buildah.stages_hold = 0;
    let (installed, log) = shop.installs("two", "c");
    assert!(
        !installed && log.contains("of earlier stages run again at the next build: at most 0 MB"),
        "{log}"
    );
    assert!(shop.installs("two", "d").0, "no more than may be kept");
}

#[test]
fn a_build_that_fails_leaves_the_next_one_its_steps_and_those_of_the_last_that_did_not() {
    let mut shop = Shop::new("stages-failed");
    shop.dockerfile = dockerfile("RUN exit 3");
    assert!(shop.installs("one", "a").0);
    shop.dockerfile = dockerfile("RUN echo 1 > /one");
    assert!(!shop.installs("one", "a").0, "what the failed one did");
    let held = shop.holds();
    assert!(
        !shop.installs("one", "b").0,
        "what the failed one did, which the good one's last step stands on"
    );
    shop.dockerfile = dockerfile("RUN exit 3");
    assert!(shop.installs("two", "b").0);
    shop.dockerfile = dockerfile("RUN echo 1 > /one");
    assert!(!shop.installs("one", "b").0, "what the last good one did");
    assert_eq!(shop.holds(), held, "what the failed one did");
}

/// An index of images with a layer each, of 10 bytes, on the one before it where there is one: `(id, layer, below)`.
fn index(images: &[(&str, &str, &str)]) -> Index {
    let data = TempDir::new("buildah-index");
    let store = super::super::store::Stores::new(data.path()).of("prj_a.production").unwrap();
    let layers = images.iter().map(|(_, id, parent)| {
        let parent = if parent.is_empty() { String::new() } else { format!(r#","parent":"{parent}""#) };
        format!(r#"{{"id":"{id}","diff-size":10{parent}}}"#)
    });
    let named = images.iter().map(|(id, layer, _)| {
        let names = if id.starts_with("aa") { r#""localhost/weft-prj_a:latest""# } else { "" };
        format!(r#"{{"id":"{id}","layer":"{layer}","names":[{names}]}}"#)
    });
    for (what, all) in [("layers", layers.collect::<Vec<_>>()), ("images", named.collect())] {
        let folder = store.root().join(format!("overlay-{what}"));
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join(format!("{what}.json")), format!("[{}]", all.join(","))).unwrap();
    }
    Index::of(&store).unwrap()
}

fn kept(index: &Index, hold: u64) -> (Vec<&str>, usize) {
    let used: Vec<&Image> = index.images.iter().collect();
    let last = Last::of(index, &used, true, hold);
    (last.keeps.iter().map(|image| image.id.as_str()).collect(), last.left)
}

#[test]
fn keeps_the_last_image_of_each_stage_as_far_as_there_is_room() {
    let two = [("d1", "l1", "base"), ("d2", "l2", "l1"), ("b1", "l3", "l2"), ("t1", "l4", "base")];
    let own = [("aa1", "l5", "base"), ("aa2", "l6", "l5")];
    let index = index(&[&two[..], &own[..]].concat());
    assert_eq!(kept(&index, 40), (vec!["b1", "t1"], 0), "the project's own image has a name");
    assert_eq!(kept(&index, 30), (vec!["b1"], 1));
    assert_eq!(kept(&index, 29), (vec!["d2"], 2), "the steps that fit");
    assert_eq!(kept(&index, 9), (vec![], 4));
}

#[test]
fn takes_from_a_log_only_images_the_store_holds_whatever_a_step_prints() {
    let id = |letter: &str| letter.repeat(64);
    let (first, second, third) = (id("1"), id("2"), id("3"));
    let index = index(&[(&first, "l1", ""), (&second, "l2", ""), (&third, "l3", "")]);
    let data = TempDir::new("buildah-log");
    let log = data.path().join("log");
    let before = format!("--> {third}\n");
    let long = "x".repeat(100_000);
    let printed = format!(
        "STEP 1/2: FROM {third}\n--> 222222222222\nno end to it--> Using cache {first}\n--> {first}\n\
         {long}\n--> {}\n--> 3333\n--> \u{e9}\n{third}{long}\n--> 333333333333",
        id("4")
    );
    std::fs::write(&log, format!("{before}{printed}")).unwrap();
    let used = used(&log, before.len().try_into().unwrap(), &index);
    assert_eq!(used.iter().map(|image| image.id.as_str()).collect::<Vec<_>>(), [&second, &first]);
}
