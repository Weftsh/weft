//! A team's daily allowance of projects and servers on a hosted control plane (decision 0088): a slot taken before
//! each is added, and given back when the add is refused after all.

use weft_domain::TeamId;
use weft_domain::allowance::{Added, Allowances as PerDay, DAY, Spent};
use weft_ports::{AllowanceStore, AllowanceStoreError, Clock, Ids, Took};

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum AllowanceError {
    #[error("{0}")]
    Spent(#[from] Spent),
    #[error("allowances are unavailable right now: {0}")]
    Unavailable(String),
}

impl From<AllowanceStoreError> for AllowanceError {
    fn from(error: AllowanceStoreError) -> Self {
        match error {
            AllowanceStoreError::Unavailable(detail) => Self::Unavailable(detail),
        }
    }
}

/// One of a team's allowance, taken for an add under way: given back if the add is refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Slot(String);

#[derive(Debug)]
pub struct Allowances<'a, S: ?Sized, C: ?Sized, I: ?Sized> {
    pub store: &'a S,
    pub clock: &'a C,
    pub ids: &'a I,
    /// What the operator allows a team in a day (`WEFT_PROJECTS_PER_DAY`, `WEFT_SERVERS_PER_DAY`).
    pub per_day: PerDay,
}

impl<S: AllowanceStore + ?Sized, C: Clock + ?Sized, I: Ids + ?Sized> Allowances<'_, S, C, I> {
    /// Takes one of `team`'s allowance of `kind` for an add about to be made; nothing to take where the operator set
    /// none. At the allowance, refused with how long until the next may be added.
    pub async fn take(&self, team: &TeamId, kind: Added) -> Result<Option<Slot>, AllowanceError> {
        let Some(allowance) = self.per_day.of(kind) else { return Ok(None) };
        let now = self.clock.now();
        let id = self.ids.next("alw");
        match self.store.take(team, kind, allowance, now, &id).await? {
            Took::Slot => Ok(Some(Slot(id))),
            Took::Spent { oldest } => {
                let wait = DAY.saturating_sub(now.since(oldest));
                Err(Spent { kind, allowance, wait }.into())
            }
        }
    }

    /// Gives back a slot whose add was refused, so it counts for nothing.
    pub async fn give_back(&self, slot: Slot) -> Result<(), AllowanceError> {
        Ok(self.store.give_back(&slot.0).await?)
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use weft_adapter_fakes::{ManualClock, MemoryAllowances, SequentialIds};
    use weft_testkit::block_on;

    use super::*;

    struct World {
        store: MemoryAllowances,
        clock: ManualClock,
        ids: SequentialIds,
    }

    impl World {
        fn new() -> Self {
            let clock = ManualClock::at(400 * 24 * 3_600_000);
            Self { store: MemoryAllowances::default(), clock, ids: SequentialIds::default() }
        }

        fn allowances(
            &self,
            projects: Option<u32>,
        ) -> Allowances<'_, MemoryAllowances, ManualClock, SequentialIds> {
            Allowances {
                store: &self.store,
                clock: &self.clock,
                ids: &self.ids,
                per_day: PerDay { projects, servers: None },
            }
        }
    }

    fn team() -> TeamId {
        TeamId::parse("team_acme").unwrap()
    }

    #[test]
    fn takes_nothing_where_the_operator_allows_any_number() {
        let world = World::new();
        for _ in 0..50 {
            assert_eq!(block_on(world.allowances(None).take(&team(), Added::Project)), Ok(None));
        }
    }

    #[test]
    fn says_how_long_until_the_oldest_leaves_the_day() {
        let world = World::new();
        let allowances = world.allowances(Some(2));
        assert!(block_on(allowances.take(&team(), Added::Project)).unwrap().is_some());
        world.clock.advance(Duration::from_secs(3600));
        assert!(block_on(allowances.take(&team(), Added::Project)).unwrap().is_some());
        world.clock.advance(Duration::from_secs(2 * 3600));
        let refused = block_on(allowances.take(&team(), Added::Project)).unwrap_err();
        let spent = Spent { kind: Added::Project, allowance: 2, wait: Duration::from_secs(21 * 3600) };
        assert_eq!(refused, AllowanceError::Spent(spent));
        assert!(refused.to_string().ends_with("the next can be added in 21 hours."), "{refused}");
        world.clock.advance(Duration::from_secs(21 * 3600));
        assert!(block_on(allowances.take(&team(), Added::Project)).unwrap().is_some());
    }

    #[test]
    fn a_slot_given_back_counts_for_nothing() {
        let world = World::new();
        let allowances = world.allowances(Some(1));
        let slot = block_on(allowances.take(&team(), Added::Project)).unwrap().unwrap();
        block_on(allowances.give_back(slot)).unwrap();
        assert!(block_on(allowances.take(&team(), Added::Project)).unwrap().is_some());
        assert!(block_on(allowances.take(&team(), Added::Project)).is_err());
    }
}
