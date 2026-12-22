use proptest::prelude::*;
use weft_adapter_fakes::{ManualClock, MemoryEnv, TestSealer};
use weft_testkit::block_on;

use super::*;

#[derive(Default)]
struct World {
    store: MemoryEnv,
    sealer: TestSealer,
    clock: ManualClock,
}

const EDIT: EnvEdit<'_> =
    EnvEdit { name: "KEY", value: "", targets: "", only: false, reach: Reach::Production };

impl World {
    fn vars(&self) -> EnvVars<'_, MemoryEnv, TestSealer, ManualClock> {
        EnvVars { store: &self.store, sealer: &self.sealer, clock: &self.clock }
    }

    /// KEY's value in production and in previews.
    fn values(&self) -> [Option<String>; 2] {
        [EnvTarget::Production, EnvTarget::Preview]
            .map(|target| block_on(self.vars().values(&shop(), target)).unwrap().remove("KEY"))
    }

    fn set(&self, target: &str, value: &str) {
        block_on(self.vars().set(&shop(), "KEY", value, target, false)).unwrap();
    }
}

fn shop() -> ProjectId {
    ProjectId::parse("prj_shop").unwrap()
}

#[test]
fn a_dry_run_says_what_the_edit_would_do_and_does_none_of_it() {
    let world = World::default();
    world.set("production", "live");
    for edit in [EDIT, EnvEdit { value: "new", ..EDIT }, EnvEdit { targets: "preview", only: true, ..EDIT }] {
        let would = block_on(world.vars().would_edit(&shop(), &edit)).unwrap();
        assert_eq!(world.values(), [Some("live".to_owned()), None], "{edit:?}");
        let again = World::default();
        again.set("production", "live");
        assert_eq!(block_on(again.vars().edit(&shop(), &edit)), Ok(would), "{edit:?}");
        assert_ne!(again.values(), world.values(), "{edit:?}");
    }
}

#[test]
fn an_edit_of_nothing_a_name_weft_sets_or_an_environment_there_is_none_of_is_refused_dry_run_or_not() {
    let world = World::default();
    let refused = [
        EDIT,
        EnvEdit { name: "PORT", value: "8080", ..EDIT },
        EnvEdit { name: "9LIVES", value: "x", ..EDIT },
        EnvEdit { value: "x", targets: "staging", ..EDIT },
    ];
    for edit in refused {
        let would = block_on(world.vars().would_edit(&shop(), &edit));
        assert!(matches!(would, Err(EnvVarError::Invalid(_))), "{edit:?}: {would:?}");
        assert_eq!(block_on(world.vars().edit(&shop(), &edit)), would, "{edit:?}");
    }
    assert_eq!(world.values(), [None, None]);
}

#[test]
fn a_value_moves_to_the_other_environment_when_an_edit_is_for_that_one_only() {
    let world = World::default();
    world.set("production", "live");
    let edit = EnvEdit { targets: "preview", only: true, ..EDIT };
    let moved = block_on(world.vars().edit(&shop(), &edit)).unwrap();
    assert_eq!(moved.changed(), BTreeSet::from([EnvTarget::Production, EnvTarget::Preview]));
    assert_eq!(world.values(), [None, Some("live".to_owned())]);
}

#[test]
fn neither_an_edit_nor_an_opened_value_shows_the_value_in_debug() {
    let edit = format!("{:?}", EnvEdit { value: "sk_live_123", ..EDIT });
    let opened = format!("{:?}", Opened::of(EnvTarget::Production, "sk_live_123".to_owned()));
    assert!(!edit.contains("sk_live") && !opened.contains("sk_live"), "{edit} {opened}");
}

/// One thing asked of KEY: an edit by someone who reaches production, or by one held to previews.
fn edits() -> impl Strategy<Value = (Reach, &'static str, &'static str, bool)> {
    (
        prop::sample::select(vec![Reach::Production, Reach::Previews]),
        prop::sample::select(vec!["", "mine"]),
        prop::sample::select(vec!["", "production", "preview", "both"]),
        any::<bool>(),
    )
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 128, ..ProptestConfig::default() })]

    /// Whatever is asked, in whatever order: one held to previews never brings a preview a value only production was
    /// given, and never changes what production holds: a preview is left with what it had, what was typed, or nothing.
    #[test]
    fn one_held_to_previews_never_has_production_s_value_copied_nor_production_changed(
        asked in prop::collection::vec(edits(), 1..8),
    ) {
        let world = World::default();
        world.set("production", "live");
        for (reach, value, targets, only) in asked {
            let before = world.values();
            let done = block_on(world.vars().edit(&shop(), &EnvEdit { name: "KEY", value, targets, only, reach }));
            let after = world.values();
            if done.is_err() {
                prop_assert_eq!(&before, &after);
            }
            if reach == Reach::Previews {
                prop_assert_eq!(&before[0], &after[0]);
                let preview = after[1].as_deref();
                prop_assert!(preview.is_none() || after[1] == before[1] || preview == Some("mine"));
            }
        }
    }
}
