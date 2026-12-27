//! Held to `specs/tla/PreviewRemoval.tla`: `ProductionKeepsItsBuilds` and `GoneIsCleared`, whatever comes between the steps
//! of two control planes' passes. The model's names for what goes wrong are in quotes.

use proptest::prelude::*;
use weft_adapter_fakes::{ManualClock, MemoryDeployments, MemoryStore};
use weft_domain::{ObjectKey, Removed, RevisionId, RevisionStatus};
use weft_ports::{DeploymentStore, ObjectStore, StoreOperation};
use weft_testkit::block_on;
use weft_testkit::deployment_store::revision;

use super::*;

const DAY: u64 = 24 * 60 * 60 * 1000;

fn project(id: &str) -> ProjectId {
    ProjectId::parse(id).unwrap()
}

fn rev(id: &str) -> RevisionId {
    RevisionId::parse(id).unwrap()
}

struct World {
    store: MemoryDeployments,
    clock: ManualClock,
    bucket: MemoryStore,
}

impl World {
    /// `made` deployed of one branch, and production's own `rev_main` live.
    fn of(made: &[&str]) -> Self {
        let world = Self {
            store: MemoryDeployments::default(),
            clock: ManualClock::at(DAY * 100),
            bucket: MemoryStore::default(),
        };
        let deployed = |id| revision(id, "prj_a", RevisionStatus::Ready, 1);
        block_on(world.store.add_revision(deployed("rev_main"))).unwrap();
        for id in made {
            let preview = weft_domain::Revision { branch: "feature".to_owned(), ..deployed(id) };
            block_on(world.store.add_revision(preview)).unwrap();
        }
        world.promotes("rev_main");
        world
    }

    fn clearing(&self) -> Clearing<'_, MemoryDeployments, ManualClock> {
        Clearing { deployments: &self.store, clock: &self.clock }
    }

    fn removes(&self) {
        let removed = Removed { at: self.clock.now(), by: "ada".to_owned() };
        block_on(self.store.remove_branch(&project("prj_a"), "feature", None, removed)).unwrap();
    }

    fn is_gone(&self, id: &RevisionId) -> bool {
        let alias = block_on(self.store.alias(&project("prj_a"))).unwrap();
        block_on(self.store.revision(&project("prj_a"), id)).unwrap().unwrap().gone(&alias)
    }

    fn promotes(&self, id: &str) {
        let shop = project("prj_a");
        let mut alias = block_on(self.store.alias(&shop)).unwrap();
        let read = alias.version();
        if !self.is_gone(&rev(id)) && alias.promote(&rev(id), RevisionStatus::Ready, read).is_ok() {
            block_on(self.store.save_alias(&shop, &alias, read)).unwrap();
        }
    }

    fn rolls_back(&self) {
        let shop = project("prj_a");
        let mut alias = block_on(self.store.alias(&shop)).unwrap();
        let read = alias.version();
        if alias.rollback(read).is_ok() {
            block_on(self.store.save_alias(&shop, &alias, read)).unwrap();
        }
    }

    fn waiting(&self) -> Vec<Uncleared> {
        block_on(self.clearing().waiting(&[project("prj_a")])).unwrap()
    }

    fn passes(&self) -> Result<(), ClearingError> {
        block_on(self.clearing().clear(&self.bucket, &self.waiting()))
    }

    fn holds(&self, keys: &[&str]) {
        for key in keys {
            block_on(self.bucket.put(&ObjectKey::parse(key).unwrap(), b"x".to_vec())).unwrap();
        }
    }

    fn held(&self) -> Vec<String> {
        block_on(self.bucket.list("")).unwrap().iter().map(ToString::to_string).collect()
    }
}

#[test]
fn deletes_a_gone_deployments_build_and_caches_at_once_and_what_came_late_a_day_after() {
    let world = World::of(&["rev_1"]);
    let own = [
        "images/prj_a/rev_1.tar.gz",
        "image-cache/prj_a/rev_1/manifest.json",
        "image-cache/prj_a/rev_1/optimised/a.webp",
        "isr/prj_a/rev_1/app/index.html",
    ];
    world.holds(&own);
    world.passes().unwrap();
    assert_eq!(world.held().len(), own.len(), "it is not removed");
    world.removes();
    world.passes().unwrap();
    assert_eq!(world.held(), [""; 0]);
    world.holds(&own);
    world.clock.advance(Duration::from_millis(DAY - 1));
    world.passes().unwrap();
    assert_eq!(world.held().len(), own.len(), "its day is not over");
    world.clock.advance(Duration::from_millis(1));
    world.passes().unwrap();
    assert_eq!((world.held(), world.waiting()), (Vec::new(), Vec::new()));
    world.clock.advance(Duration::from_millis(DAY * 9));
    assert_eq!(world.waiting(), [], "never looked at again");
}

/// One whose files are more than a pass deletes is not done until they all are, and one after it waits.
#[test]
fn a_pass_deletes_so_many_files_and_the_next_goes_on() {
    let world = World::of(&["rev_1", "rev_2"]);
    let files: Vec<String> = (0..=MOST_FILES).map(|n| format!("isr/prj_a/rev_1/{n}")).collect();
    world.holds(&files.iter().map(String::as_str).collect::<Vec<_>>());
    world.holds(&["isr/prj_a/rev_2/0"]);
    world.removes();
    world.passes().unwrap();
    assert_eq!((world.held().len(), world.waiting().len()), (2, 2));
    world.passes().unwrap();
    assert_eq!((world.held().len(), world.waiting().len()), (0, 0));
}

#[test]
fn what_the_bucket_does_not_let_go_of_is_tried_again() {
    let world = World::of(&["rev_1", "rev_2"]);
    world.holds(&["images/prj_a/rev_1.tar.gz", "images/prj_a/rev_2.tar.gz"]);
    world.removes();
    for refuses in [StoreOperation::Delete, StoreOperation::List] {
        world.bucket.deny(refuses);
        let refused = StoreError::PermissionDenied { operation: refuses };
        assert_eq!(world.passes(), Err(refused.into()));
        assert_eq!(world.waiting().len(), 2, "neither is noted");
        world.bucket.allow(refuses);
    }
    world.passes().unwrap();
    assert_eq!((world.held(), world.waiting()), (Vec::new(), Vec::new()));
}

/// Two teams have as many waiting as one read gives, and come first in it.
#[test]
fn names_every_team_something_waits_for_however_many_wait_for_another() {
    let world = World::of(&[]);
    let removes = |of: &str, many: usize| {
        for n in 0..many {
            let made = revision(&format!("{of}_{n}").replace("prj", "rev"), of, RevisionStatus::Ready, 1);
            let preview = weft_domain::Revision { branch: "feature".to_owned(), ..made };
            block_on(world.store.add_revision(preview)).unwrap();
        }
        let removed = Removed { at: world.clock.now(), by: "ada".to_owned() };
        block_on(world.store.remove_branch(&project(of), "feature", None, removed)).unwrap();
    };
    removes("prj_b", MOST_DEPLOYMENTS + 1);
    removes("prj_c", MOST_DEPLOYMENTS);
    removes("prj_e", 1);
    let team = |id: &str, its: &[&str]| {
        (TeamId::parse(id).unwrap(), its.iter().map(|of| project(of)).collect::<Vec<_>>())
    };
    let (many, full) = (team("team_1", &["prj_b"]), team("team_2", &["prj_c"]));
    let (none, one) = (team("team_3", &["prj_a"]), team("team_4", &["prj_d", "prj_e"]));
    let asked = TeamsProjects::from([many.clone(), full.clone(), none, one.clone(), team("team_5", &[])]);
    let found = block_on(world.clearing().teams_waiting(asked)).unwrap();
    assert_eq!(found, TeamsProjects::from([many, full, one]));
}

proptest! {
    /// "hasty", "once" and "since-removal".
    #[test]
    fn production_keeps_its_builds_and_what_is_gone_is_cleared(calls in proptest::collection::vec(0..10_u8, 1..40)) {
        let world = World::of(&["rev_1"]);
        let (key, one) = ("images/prj_a/rev_1.tar.gz", rev("rev_1"));
        let mut read = [Vec::new(), Vec::new()];
        let (mut sending, mut there) = (false, false);
        for call in calls {
            match call {
                0 => world.promotes("rev_1"),
                1 => world.promotes("rev_main"),
                2 => world.rolls_back(),
                3 => world.removes(),
                // Only one that is not gone is given a seal.
                4 => sending |= !world.is_gone(&one),
                5 | 6 => read[usize::from(call) - 5] = world.waiting(),
                7 | 8 => {
                    let gone = std::mem::take(&mut read[usize::from(call) - 7]);
                    block_on(world.clearing().clear(&world.bucket, &gone)).unwrap();
                }
                _ => {
                    // What was on its way arrives well within the day.
                    if std::mem::take(&mut sending) {
                        world.holds(&[key]);
                        there = true;
                    }
                    world.clock.advance(Duration::from_millis(DAY));
                }
            }
            if !world.is_gone(&one) {
                prop_assert_eq!(!world.held().is_empty(), there, "production may need it");
            }
        }
        if sending {
            world.holds(&[key]);
        }
        if world.is_gone(&one) {
            // Two passes, the second a day after the first.
            for _ in 0..2 {
                world.passes().unwrap();
                world.clock.advance(Duration::from_millis(DAY));
            }
            prop_assert_eq!((world.held(), world.waiting()), (Vec::new(), Vec::new()));
        }
    }
}
