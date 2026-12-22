//! Base images no build starts from, against real buildah and stores of each test's own.

use weft_ports::ImageBuilder;

use super::super::testing::{Own, SHOP};
use super::*;

const MONTH: Duration = UNUSED_FOR;
const DAY: Duration = LOOKED_AT_AGAIN;

impl Own {
    /// Puts `localhost/<name>`, made by `dockerfile`, among the base images, last started from `ago`.
    fn base(&self, name: &str, dockerfile: &str, ago: Duration) {
        let context = self.checkout(&format!("base-{name}"), &[("Dockerfile", dockerfile), (name, name)]);
        let (base, tag) = (self.buildah.stores.base().unwrap(), format!("localhost/{name}"));
        let mut build = self.buildah.command(&base);
        let made = build.args(["build", "--quiet", "--tag", &tag]).arg(&context).output().unwrap();
        assert!(made.status.success(), "{}", String::from_utf8_lossy(&made.stderr));
        self.mark(name).pulled();
        assert!(self.mark(name).date(ago));
    }

    fn mark(&self, name: &str) -> Mark {
        Mark::of(&self.buildah.stores.base_images(), &format!("localhost/{name}"))
    }

    /// Whether the image is there, and marked as there.
    fn has(&self, name: &str) -> bool {
        let base = self.buildah.stores.base_images();
        let there = self.buildah.images(&base, Some(&format!("localhost/{name}"))).is_some();
        assert_eq!(there, self.mark(name).0.exists(), "{name}");
        there
    }

    /// Builds the project from `dockerfile`, which it only does with its store whole.
    fn builds(&self, dockerfile: &str) {
        let built = self.build(&self.checkout("shop", &[("Dockerfile", dockerfile)]));
        assert!(built.config.is_ok(), "{built:?}");
    }
}

#[test]
fn a_base_image_goes_once_no_build_has_started_from_it_for_a_month_and_nothing_stands_on_it() {
    let own = Own::new("bases-unused");
    own.base("unused", "FROM scratch\nCOPY unused /\n", MONTH);
    own.base("recent", "FROM scratch\nCOPY recent /\n", MONTH - DAY);
    own.base("left", "FROM scratch\nCOPY left /\n", MONTH);
    own.builds("FROM localhost/left\nCOPY Dockerfile /\n");
    own.buildah.prune_unused();
    assert!(!own.has("unused"));
    assert!(own.has("recent"));
    assert!(own.has("left"), "the project's image stands on it, whichever it is built from next");
    // Asked again in a day, and not at every look until then.
    assert!(own.mark("left").unused_for() < MONTH);
    own.builds("FROM localhost/recent\nCOPY Dockerfile /\n");
    own.mark("left").date(MONTH);
    own.buildah.prune_unused();
    assert!(!own.has("left"), "nothing does any more");
    own.builds("FROM localhost/recent\nCOPY Dockerfile /again\n");
}

/// As a repository leaves it that went from `node:22` to `node:22-bookworm`: one image, by two names.
#[test]
fn a_name_no_build_uses_of_an_image_kept_for_its_other_is_left_for_a_day_too() {
    let own = Own::new("bases-named-twice");
    own.base("now", "FROM scratch\nCOPY now /\n", MONTH - DAY);
    let base = own.buildah.stores.base_images();
    let tagged = own.buildah.command(&base).args(["tag", "localhost/now", "localhost/before"]).status();
    assert!(tagged.unwrap().success());
    own.mark("before").pulled();
    own.mark("before").date(MONTH);
    own.buildah.prune_unused();
    assert!(own.has("now") && own.has("before"));
    assert!(own.mark("before").unused_for() < MONTH, "else every look under the floor asks buildah again");
    own.mark("now").date(MONTH);
    own.mark("before").date(MONTH);
    own.buildah.prune_unused();
    assert!(!own.has("now") && !own.has("before"));
}

/// Two base images made one from the other share their first layers, and buildah keeps each layer once.
#[test]
fn a_layer_two_base_images_share_stays_with_the_last_of_them() {
    let own = Own::new("bases-shared");
    own.base("lower", "FROM scratch\nCOPY lower /\n", MONTH);
    own.base("upper", "FROM localhost/lower\nCOPY upper /\n", MONTH);
    own.builds("FROM localhost/lower\nCOPY Dockerfile /\n");
    own.buildah.prune_unused();
    assert!(own.has("lower") != own.has("upper"), "one of the two is enough");
    own.builds("FROM scratch\nCOPY Dockerfile /\n");
}

#[test]
fn no_base_image_goes_while_a_store_cannot_be_read_or_a_build_is_under_way() {
    let mut own = Own::new("bases-unread");
    own.base("unused", "FROM scratch\nCOPY unused /\n", MONTH);
    let building = own.buildah.stores.base().unwrap().building().unwrap();
    own.buildah.prune_unused();
    assert!(own.has("unused"), "a build may be about to start from it");
    drop(building);
    let buildah = std::mem::replace(&mut own.buildah.program, PathBuf::from("/nonexistent/buildah"));
    own.buildah.prune_unused();
    own.buildah.program = buildah;
    assert!(own.has("unused"), "nor where buildah cannot say what is there");
    assert!(own.mark("unused").date(MONTH));
    let layers = own.store(SHOP).root().join("overlay-layers");
    std::fs::create_dir_all(&layers).unwrap();
    std::fs::write(layers.join("layers.json"), "in another way").unwrap();
    own.buildah.prune_unused();
    assert!(own.has("unused"), "who knows what stands on it");
    assert!(own.mark("unused").unused_for() < MONTH);
}
