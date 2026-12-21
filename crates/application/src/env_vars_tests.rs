use weft_adapter_fakes::{ManualClock, MemoryEnv, TestSealer};
use weft_testkit::block_on;

use super::*;

struct World {
    store: MemoryEnv,
    sealer: TestSealer,
    clock: ManualClock,
}

impl World {
    fn new() -> Self {
        Self { store: MemoryEnv::default(), sealer: TestSealer::default(), clock: ManualClock::at(7) }
    }

    fn vars(&self) -> EnvVars<'_, MemoryEnv, TestSealer, ManualClock> {
        EnvVars { store: &self.store, sealer: &self.sealer, clock: &self.clock }
    }
}

fn shop() -> ProjectId {
    ProjectId::parse("prj_shop").unwrap()
}

#[test]
fn sets_a_variable_for_both_environments_by_default() {
    let world = World::new();
    let set = block_on(world.vars().set(&shop(), "DATABASE_URL", "postgres://db", "", false)).unwrap();
    assert_eq!((set.name.as_str(), set.targets.len(), set.replaced.len()), ("DATABASE_URL", 2, 0));
    for target in EnvTarget::ALL {
        let values = block_on(world.vars().values(&shop(), target)).unwrap();
        assert_eq!(values["DATABASE_URL"], "postgres://db");
    }
}

#[test]
fn keeps_a_value_per_environment() {
    let world = World::new();
    block_on(world.vars().set(&shop(), "API_URL", "https://api", "production", false)).unwrap();
    block_on(world.vars().set(&shop(), "API_URL", "https://staging", "preview", false)).unwrap();
    assert_eq!(
        block_on(world.vars().values(&shop(), EnvTarget::Production)).unwrap()["API_URL"],
        "https://api"
    );
    assert_eq!(
        block_on(world.vars().values(&shop(), EnvTarget::Preview)).unwrap()["API_URL"],
        "https://staging"
    );
}

#[test]
fn lists_names_and_environments_never_values() {
    let world = World::new();
    block_on(world.vars().set(&shop(), "B_KEY", "secret-b", "preview", false)).unwrap();
    block_on(world.vars().set(&shop(), "A_KEY", "secret-a", "", false)).unwrap();
    let listing = block_on(world.vars().list(&shop())).unwrap();
    let shown: Vec<(String, Vec<EnvTarget>)> =
        listing.iter().map(|l| (l.name.to_string(), l.targets.clone())).collect();
    assert_eq!(
        shown,
        [
            ("A_KEY".to_owned(), vec![EnvTarget::Production, EnvTarget::Preview]),
            ("B_KEY".to_owned(), vec![EnvTarget::Preview])
        ]
    );
    assert!(!format!("{listing:?}").contains("secret"));
}

#[test]
fn stores_only_sealed_values() {
    let world = World::new();
    block_on(world.vars().set(&shop(), "STRIPE_KEY", "sk_live_123", "", false)).unwrap();
    for stored in block_on(world.store.list(&shop())).unwrap() {
        assert!(!String::from_utf8_lossy(&stored.sealed).contains("sk_live_123"));
    }
}

#[test]
fn refuses_bad_names_reserved_names_and_unknown_environments() {
    let world = World::new();
    let set = |name: &str, targets: &str| block_on(world.vars().set(&shop(), name, "x", targets, false));
    assert!(matches!(set("9LIVES", ""), Err(EnvVarError::Invalid(EnvError::InvalidName(_)))));
    assert!(matches!(set("PORT", ""), Err(EnvVarError::Invalid(EnvError::Reserved(_)))));
    assert!(matches!(set("KEY", "staging"), Err(EnvVarError::Invalid(EnvError::UnknownEnvironment(_)))));
    assert!(block_on(world.store.list(&shop())).unwrap().is_empty());
}

#[test]
fn says_which_variable_no_longer_opens() {
    let world = World::new();
    block_on(world.vars().set(&shop(), "KEY", "value", "production", false)).unwrap();
    // The same sealed bytes moved to another name, as a tampered store would hold them.
    let mut moved = block_on(world.store.list(&shop())).unwrap().remove(0);
    moved.name = EnvName::parse("OTHER").unwrap();
    block_on(world.store.set(&shop(), moved)).unwrap();
    let error = block_on(world.vars().values(&shop(), EnvTarget::Production)).unwrap_err();
    assert_eq!(error, EnvVarError::Unreadable(EnvName::parse("OTHER").unwrap()));
}

#[test]
fn unsets_a_variable_everywhere() {
    let world = World::new();
    block_on(world.vars().set(&shop(), "KEY", "value", "", false)).unwrap();
    assert!(block_on(world.vars().unset(&shop(), "KEY")).unwrap());
    assert!(!block_on(world.vars().unset(&shop(), "KEY")).unwrap());
    assert!(block_on(world.vars().list(&shop())).unwrap().is_empty());
}

#[test]
fn says_which_environments_a_set_replaces() {
    let world = World::new();
    block_on(world.vars().set(&shop(), "API_URL", "https://api", "production", false)).unwrap();
    let set = block_on(world.vars().set(&shop(), "API_URL", "https://staging", "", false)).unwrap();
    assert_eq!(set.replaced, BTreeSet::from([EnvTarget::Production]));
}

#[test]
fn a_dry_run_says_what_would_change_and_changes_nothing() {
    let world = World::new();
    block_on(world.vars().set(&shop(), "API_URL", "https://api", "production", false)).unwrap();
    let would = block_on(world.vars().would_set(&shop(), "API_URL", "https://staging", "", false)).unwrap();
    assert_eq!((would.targets.len(), would.replaced.len()), (2, 1));
    assert!(block_on(world.vars().would_unset(&shop(), "API_URL")).unwrap());
    assert!(!block_on(world.vars().would_unset(&shop(), "MISSING")).unwrap());
    let production = block_on(world.vars().values(&shop(), EnvTarget::Production)).unwrap();
    assert_eq!(production["API_URL"], "https://api");
    assert!(block_on(world.vars().values(&shop(), EnvTarget::Preview)).unwrap().is_empty());
}

#[test]
fn a_dry_run_is_refused_for_what_the_change_would_be_refused_for() {
    let world = World::new();
    let refused = block_on(world.vars().would_set(&shop(), "PORT", "8080", "", false));
    assert!(matches!(refused, Err(EnvVarError::Invalid(_))), "{refused:?}");
    let refused = block_on(world.vars().would_set(&shop(), "KEY", "x", "staging", false));
    assert!(matches!(refused, Err(EnvVarError::Invalid(_))), "{refused:?}");
    let refused = block_on(world.vars().would_unset(&shop(), "9LIVES"));
    assert!(matches!(refused, Err(EnvVarError::Invalid(_))), "{refused:?}");
}

#[test]
fn lists_names_without_values() {
    let world = World::new();
    block_on(world.vars().set(&shop(), "SECRET", "hidden", "", false)).unwrap();
    let listing = block_on(world.vars().list(&shop())).unwrap();
    assert_eq!(listing[0].name.as_str(), "SECRET");
    assert!(!format!("{listing:?}").contains("hidden"));
}

#[test]
fn copies_between_projects_resealing_without_returning_values() {
    let world = World::new();
    let other = ProjectId::parse("prj_other").unwrap();
    block_on(world.vars().set(&shop(), "SHARED", "plain", "production", false)).unwrap();
    block_on(world.vars().set(&shop(), "EXTRA", "copied", "production", false)).unwrap();
    block_on(world.vars().set(&other, "SHARED", "old", "production", false)).unwrap();
    let preview =
        block_on(world.vars().copy_from(&shop(), &other, EnvTarget::Production, &[], false, true)).unwrap();
    assert_eq!(preview.skipped.iter().map(|n| n.as_str()).collect::<Vec<_>>(), ["SHARED"]);
    assert!(preview.copied.iter().any(|n| n.as_str() == "EXTRA"));
    let preview_words = format!("{preview:?}");
    assert!(!preview_words.contains("plain"), "{preview_words}");
    assert!(!preview_words.contains("from-source"), "{preview_words}");
    let done =
        block_on(world.vars().copy_from(&shop(), &other, EnvTarget::Production, &[], true, false)).unwrap();
    assert!(done.overwritten.iter().any(|n| n.as_str() == "SHARED"));
    assert_eq!(block_on(world.vars().values(&other, EnvTarget::Production)).unwrap()["SHARED"], "plain");
    assert_eq!(block_on(world.vars().values(&other, EnvTarget::Production)).unwrap()["EXTRA"], "copied");
}

#[test]
fn keeps_a_value_when_set_with_an_empty_string_on_edit() {
    let world = World::new();
    block_on(world.vars().set(&shop(), "KEY", "kept", "production", false)).unwrap();
    let set = block_on(world.vars().set(&shop(), "KEY", "", "", false)).unwrap();
    assert_eq!(set.targets.len(), 2);
    assert_eq!(block_on(world.vars().values(&shop(), EnvTarget::Preview)).unwrap()["KEY"], "kept");
}
