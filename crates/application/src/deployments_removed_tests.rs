//! What production makes of a removed deployment (decision 0258, `specs/tla/PreviewRemoval.tla`): one that is gone is
//! never one production is pointed at again (`GoneForGood`), wherever a removal comes between the steps of a promote, a
//! rollback or a build that goes live (`must-fail-read-first`, `must-fail-unnoticed`).

use proptest::prelude::*;
use weft_domain::{ProductionAlias, Removed, Timestamp};
use weft_ports::DeploymentStore;
use weft_testkit::block_on;

use super::*;

fn removes(world: &World, branch: &str) -> Vec<RevisionId> {
    let removed = Removed { at: Timestamp::from_millis(9), by: "ana".to_owned() };
    block_on(world.store.remove_branch(&project().id, branch, None, removed)).unwrap()
}

fn promote(world: &World, id: &RevisionId) -> Result<Revision, DeployError> {
    block_on(world.deployments().promote(&project().id, id))
}

fn is_gone(world: &World, id: &RevisionId) -> bool {
    let alias = block_on(world.store.alias(&project().id)).unwrap();
    block_on(world.deployments().find(&project().id, id)).unwrap().gone(&alias)
}

/// `release`, deployed while it was the production branch: production's, never served, and ready or still building.
fn of_a_former_production_branch(world: &World, ready: bool) -> RevisionId {
    let before = Project { production_branch: "release".to_owned(), ..project() };
    let made = block_on(world.deployments().start(&before, "release", None)).unwrap().id;
    if ready {
        block_on(world.store.set_status(
            &project().id,
            &made,
            RevisionStatus::Ready,
            None,
            Vec::new(),
            None,
            None,
        ))
        .unwrap();
    }
    made
}

#[test]
fn refuses_to_promote_one_that_is_gone_and_says_what_to_do() {
    let world = World::new();
    let old = of_a_former_production_branch(&world, true);
    let live = world.built("main", true);
    assert_eq!(removes(&world, "release"), std::slice::from_ref(&old));
    let refused = promote(&world, &old).unwrap_err();
    assert_eq!(refused, DeployError::Gone(old));
    assert!(refused.to_string().contains("its preview was removed"), "{refused}");
    assert!(refused.to_string().contains("deploy the branch again"), "{refused}");
    assert_eq!(world.production(), Some(live));
}

#[test]
fn promotes_and_rolls_back_to_a_removed_one_production_can_still_go_back_to() {
    let world = World::new();
    let (first, second) = (world.built("main", true), world.built("main", true));
    assert_eq!(removes(&world, "main").len(), 2);
    assert_eq!(world.production(), Some(second.clone()), "it goes on serving what it did");
    assert_eq!(promote(&world, &first).unwrap().id, first);
    assert_eq!(world.production(), Some(first));
    assert_eq!(block_on(world.deployments().rollback(&project().id)).unwrap().id, second);
    assert_eq!(world.production(), Some(second));
}

/// A promote reads the alias, the deployment, and what it passes over, then writes.
#[test]
fn refuses_a_promote_whose_deployment_is_removed_between_any_two_of_its_steps() {
    for read in 1..=3 {
        let world = World::new();
        let old = of_a_former_production_branch(&world, true);
        let live = world.built("main", true);
        world.store.remove_after(read, &project().id, "release");
        assert_eq!(promote(&world, &old), Err(DeployError::Gone(old.clone())), "after read {read}");
        assert!(is_gone(&world, &old));
        assert_eq!(world.production(), Some(live));
    }
}

#[test]
fn rolls_back_though_what_it_goes_back_to_is_removed_between_its_steps() {
    for read in 1..=2 {
        let world = World::new();
        let first = world.built("main", true);
        world.built("main", true);
        world.store.remove_after(read, &project().id, "main");
        assert_eq!(block_on(world.deployments().rollback(&project().id)).unwrap().id, first);
        assert!(removes(&world, "main").is_empty(), "removed after read {read}");
        assert_eq!(world.production(), Some(first));
    }
}

#[test]
fn a_build_that_ends_after_its_deployment_was_removed_does_not_go_live() {
    let world = World::new();
    let building = of_a_former_production_branch(&world, false);
    removes(&world, "release");
    world.finished(&building);
    assert_eq!(world.production(), None, "production serves nothing yet, and not this");
    world.finished(&building);
    assert_eq!(world.production(), None, "nor as its end is told again");
}

/// The end is told, its deployment is kept ready, and the write that puts it live is lost: it is told again later.
#[test]
fn a_build_whose_end_is_told_late_does_not_go_live_once_it_is_removed() {
    let world = World::new();
    let building = of_a_former_production_branch(&world, false);
    world.store.lose_write(2);
    let (shop, deployments) = (project().id, world.deployments());
    let told = deployments.finish(&shop, &building, BuildEnd::Ready, Vec::new(), None, None);
    assert!(matches!(block_on(told), Err(DeployError::Unavailable(_))));
    removes(&world, "release");
    world.finished(&building);
    assert_eq!(world.production(), None);
}

/// A build that ends reads its deployment, the alias and what else was deployed, then writes.
#[test]
fn a_build_does_not_go_live_when_it_is_removed_between_any_two_steps_of_its_end() {
    for serves in [false, true] {
        for read in 1..=3 {
            let world = World::new();
            let live = serves.then(|| world.built("main", true));
            let building = of_a_former_production_branch(&world, false);
            world.store.remove_after(read, &project().id, "release");
            world.finished(&building);
            assert!(is_gone(&world, &building), "removed after read {read}");
            assert_eq!(world.production(), live, "after read {read}");
        }
    }
}

#[test]
fn one_pushed_out_of_what_production_can_go_back_to_is_gone() {
    // By a rollback, which forgets what was served since.
    let world = World::new();
    let first = world.built("main", true);
    let second = world.built("main", true);
    removes(&world, "main");
    assert!(!is_gone(&world, &second));
    block_on(world.deployments().rollback(&project().id)).unwrap();
    assert!(is_gone(&world, &second) && !is_gone(&world, &first));
    assert_eq!(promote(&world, &second), Err(DeployError::Gone(second)));
    // By a deploy and by a promote, each of which production serves ahead of it.
    for by_promote in [false, true] {
        let world = World::new();
        keeps_one(&world);
        let waits = by_promote.then(|| of_a_former_production_branch(&world, true));
        let removed = world.built("main", true);
        removes(&world, "main");
        world.built("main", true);
        assert!(!is_gone(&world, &removed), "a rollback goes back to it");
        match waits {
            Some(other) => drop(promote(&world, &other).unwrap()),
            None => drop(world.built("main", true)),
        }
        assert!(is_gone(&world, &removed));
        assert_eq!(promote(&world, &removed), Err(DeployError::Gone(removed)));
    }
}

/// An alias that keeps one earlier revision, for what is pushed out of it to be few deploys away.
fn keeps_one(world: &World) {
    block_on(world.store.save_alias(&project().id, &ProductionAlias::with_history(1), 0)).unwrap();
}

proptest! {
    /// `GoneForGood`: whatever is asked, in any order, with a removal at any step, one that is gone stays gone.
    #[test]
    fn one_that_is_gone_stays_gone(calls in proptest::collection::vec((0..6_u8, 0..8_usize), 1..24)) {
        let world = World::new();
        keeps_one(&world);
        let mut made = Vec::new();
        let mut gone = std::collections::BTreeSet::new();
        for (call, n) in calls {
            let nth = made.get(n % made.len().max(1)).cloned();
            match (call, nth) {
                (0, _) => made.push(world.started()),
                (1, Some(id)) => world.finished(&id),
                (2, Some(id)) => drop(promote(&world, &id)),
                (3, _) => drop(block_on(world.deployments().rollback(&project().id))),
                (4, _) => drop(removes(&world, "main")),
                (5, _) => world.store.remove_after(u32::try_from(n).unwrap() + 1, &project().id, "main"),
                _ => made.push(world.built("main", true)),
            }
            for id in &made {
                prop_assert!(is_gone(&world, id) || !gone.contains(id), "{id} came back");
            }
            gone.extend(made.iter().filter(|id| is_gone(&world, id)).cloned());
        }
    }
}
