use proptest::prelude::*;

use super::*;

fn rev(n: u32) -> RevisionId {
    RevisionId::parse(&format!("rev-{n}")).unwrap()
}

fn promoted(revisions: &[u32]) -> ProductionAlias {
    let mut alias = ProductionAlias::default();
    for n in revisions {
        alias.promote(&rev(*n), RevisionStatus::Ready, alias.version()).unwrap();
    }
    alias
}

#[test]
fn points_production_at_a_ready_revision() {
    let alias = promoted(&[1]);
    assert_eq!(alias.current(), Some(&rev(1)));
    assert_eq!(alias.rollback_target(), None);
}

#[test]
fn refuses_a_promote_that_read_it_before_it_moved_on() {
    let (before, mut alias) = (promoted(&[1]), promoted(&[1]));
    alias.move_on();
    let read = before.version();
    assert_eq!(
        alias.promote(&rev(2), RevisionStatus::Ready, read),
        Err(AliasError::Conflict { read, now: read + 1 })
    );
    assert_eq!((alias.current(), alias.previous()), (before.current(), before.previous()));
}

#[test]
fn refuses_a_revision_that_is_not_ready() {
    let mut alias = promoted(&[1]);
    let read = alias.version();
    assert_eq!(alias.promote(&rev(2), RevisionStatus::Building, read), Err(AliasError::NotReady(rev(2))));
    assert_eq!(alias.promote(&rev(2), RevisionStatus::Failed, read), Err(AliasError::NotReady(rev(2))));
    assert_eq!(alias.current(), Some(&rev(1)));
}

#[test]
fn rolls_back_to_the_previous_revision_without_a_rebuild() {
    let mut alias = promoted(&[1, 2]);
    assert_eq!(alias.rollback(alias.version()), Ok(rev(1)));
    assert_eq!(alias.current(), Some(&rev(1)));
}

#[test]
fn says_when_there_is_nothing_to_roll_back_to() {
    let mut alias = promoted(&[1]);
    assert_eq!(alias.rollback(alias.version()), Err(AliasError::NothingToRollBackTo));
    assert_eq!(alias.current(), Some(&rev(1)));
}

#[test]
fn lets_only_one_of_two_racing_promotes_win() {
    let mut alias = promoted(&[1]);
    let read = alias.version();
    assert_eq!(alias.promote(&rev(2), RevisionStatus::Ready, read), Ok(()));
    assert_eq!(
        alias.promote(&rev(3), RevisionStatus::Ready, read),
        Err(AliasError::Conflict { read, now: read + 1 })
    );
    assert_eq!(alias.current(), Some(&rev(2)));
}

#[test]
fn keeps_only_as_much_history_as_it_was_told() {
    let mut alias = ProductionAlias::with_history(2);
    for n in 1..=4 {
        alias.promote(&rev(n), RevisionStatus::Ready, alias.version()).unwrap();
    }
    assert!(alias.retains(&rev(4)) && alias.retains(&rev(3)) && alias.retains(&rev(2)));
    assert!(!alias.retains(&rev(1)), "the oldest revision falls out of the history, so its image may go");
    assert_eq!(alias.rollback(alias.version()), Ok(rev(3)));
    assert_eq!(alias.rollback(alias.version()), Ok(rev(2)));
    assert_eq!(alias.rollback(alias.version()), Err(AliasError::NothingToRollBackTo));
}

#[test]
fn comes_back_whole_from_what_a_store_kept() {
    let alias = promoted(&[1, 2, 3]);
    let stored = ProductionAlias::from_parts(
        alias.current().cloned(),
        alias.previous().to_vec(),
        alias.keep(),
        alias.version(),
        alias.rolled_back(),
    );
    assert_eq!(stored, alias);
}

#[test]
fn takes_a_finished_build_live_only_when_it_is_newer_than_what_production_serves() {
    let mut alias = ProductionAlias::default();
    assert_eq!(alias.promote_finished(&rev(2), RevisionStatus::Ready, true, alias.version()), Ok(true));
    assert_eq!(
        alias.promote_finished(&rev(1), RevisionStatus::Ready, false, alias.version()),
        Ok(false),
        "an earlier push whose build was slower stays a deployment of its own"
    );
    assert_eq!(alias.current(), Some(&rev(2)));
    assert_eq!(alias.promote_finished(&rev(3), RevisionStatus::Ready, true, alias.version()), Ok(true));
    assert_eq!(alias.current(), Some(&rev(3)));
    let stale = alias.version() - 1;
    assert!(matches!(
        alias.promote_finished(&rev(4), RevisionStatus::Ready, true, stale),
        Err(AliasError::Conflict { .. })
    ));
}

#[test]
fn goes_back_past_what_production_may_not_serve_again() {
    let mut alias = ProductionAlias::default();
    for n in 1..=4 {
        alias.promote(&rev(n), RevisionStatus::Ready, alias.version()).unwrap();
    }
    let read = alias.version();
    assert_eq!(alias.rollback_to(&rev(2), read), Ok(()));
    assert_eq!(
        (alias.current(), alias.previous(), alias.rolled_back()),
        (Some(&rev(2)), &[rev(1)][..], true)
    );
    assert_eq!(alias.rollback_to(&rev(1), read), Err(AliasError::Conflict { read, now: read + 1 }));
    let read = alias.version();
    assert_eq!(alias.rollback_to(&rev(3), read), Err(AliasError::NothingToRollBackTo));
    assert_eq!((alias.current(), alias.version()), (Some(&rev(2)), read));
}

#[test]
fn holds_a_rollback_until_a_person_promotes_something() {
    let mut alias = promoted(&[1, 2]);
    assert_eq!(alias.rollback(alias.version()), Ok(rev(1)));
    assert!(alias.rolled_back());
    assert_eq!(
        alias.promote_finished(&rev(3), RevisionStatus::Ready, true, alias.version()),
        Ok(false),
        "a build still running when the person rolled back does not put production forward again"
    );
    assert_eq!(alias.current(), Some(&rev(1)));
    alias.promote(&rev(3), RevisionStatus::Ready, alias.version()).unwrap();
    assert!(!alias.rolled_back(), "promoting by hand lets builds go live again");
    assert_eq!(alias.promote_finished(&rev(4), RevisionStatus::Ready, true, alias.version()), Ok(true));
    assert_eq!(alias.current(), Some(&rev(4)));
}

#[test]
fn leaves_a_person_the_builds_they_passed_over() {
    let mut alias = promoted(&[1, 2, 3]);
    let finished = |alias: &mut ProductionAlias, n| {
        alias.promote_finished(&rev(n), RevisionStatus::Ready, true, alias.version())
    };
    alias.promote(&rev(1), RevisionStatus::Ready, alias.version()).unwrap();
    let mut alias = alias.passing_over([rev(3), rev(2)]);
    assert_eq!(finished(&mut alias, 3), Ok(false), "it stood ready as they chose an older one");
    assert_eq!(finished(&mut alias, 4), Ok(true), "a build that finishes afterwards goes live");
    assert_eq!(finished(&mut alias, 2), Ok(false), "and changes nothing of what they passed over");
    alias.promote(&rev(3), RevisionStatus::Ready, alias.version()).unwrap();
    assert!(alias.passed_over().is_empty(), "a promotion is of its own moment");
    let many = alias.passing_over((0..200).map(rev));
    assert_eq!(many.passed_over().len(), MOST_PASSED_OVER);
    assert_eq!(many.passed_over().first(), Some(&rev(0)), "the newest are kept");
    let ends: Vec<_> = (0..200).filter(|n| many.ends_newer(&rev(*n))).collect();
    assert_eq!(ends, [3, 49], "production serves the one, and what is older than the other may be forgotten");
    let few = many.passing_over([rev(5), rev(4)]);
    assert!(
        !few.ends_newer(&rev(4)),
        "none is forgotten: an older one still building goes live once it is ready"
    );
}

#[derive(Debug, Clone)]
enum Op {
    Promote(u32, bool),
    Rollback,
}

fn op() -> impl Strategy<Value = Op> {
    prop_oneof![(0..6u32, any::<bool>()).prop_map(|(n, ready)| Op::Promote(n, ready)), Just(Op::Rollback)]
}

proptest! {
    /// Production always points at a revision that was ready when promoted, and once it points anywhere it
    /// never points nowhere again.
    #[test]
    fn production_always_serves_a_ready_revision(ops in prop::collection::vec(op(), 0..40)) {
        let mut alias = ProductionAlias::default();
        let mut ready = std::collections::BTreeSet::new();
        for op in ops {
            let had_current = alias.current().is_some();
            match op {
                Op::Promote(n, is_ready) => {
                    let status = if is_ready { RevisionStatus::Ready } else { RevisionStatus::Failed };
                    if alias.promote(&rev(n), status, alias.version()).is_ok() {
                        ready.insert(rev(n));
                    }
                }
                Op::Rollback => {
                    let before = alias.rollback_target().cloned();
                    let result = alias.rollback(alias.version());
                    prop_assert_eq!(result.ok(), before);
                }
            }
            if let Some(current) = alias.current() {
                prop_assert!(ready.contains(current));
            }
            prop_assert!(!had_current || alias.current().is_some());
        }
    }
}
