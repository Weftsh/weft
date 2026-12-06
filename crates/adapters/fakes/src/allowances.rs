//! Daily allowances in memory: one lock around every slot taken, so a count and its write are one step.

use std::sync::Mutex;

use weft_domain::allowance::{Added, DAY};
use weft_domain::{TeamId, Timestamp};
use weft_ports::{AllowanceStore, AllowanceStoreError, Took};

use crate::lock;

#[derive(Debug, Clone)]
struct Slot {
    id: String,
    team: TeamId,
    kind: Added,
    taken_at: Timestamp,
}

#[derive(Debug, Default)]
pub struct MemoryAllowances(Mutex<Vec<Slot>>);

impl AllowanceStore for MemoryAllowances {
    async fn take(
        &self,
        team: &TeamId,
        kind: Added,
        allowance: u32,
        now: Timestamp,
        id: &str,
    ) -> Result<Took, AllowanceStoreError> {
        let mut slots = lock(&self.0);
        slots.retain(|slot| now.since(slot.taken_at) < DAY);
        let taken: Vec<Timestamp> = slots
            .iter()
            .filter(|slot| slot.team == *team && slot.kind == kind)
            .map(|slot| slot.taken_at)
            .collect();
        if taken.len() >= usize::try_from(allowance).unwrap_or(usize::MAX) {
            return Ok(Took::Spent { oldest: taken.into_iter().min().unwrap_or(now) });
        }
        slots.push(Slot { id: id.to_owned(), team: team.clone(), kind, taken_at: now });
        Ok(Took::Slot)
    }

    async fn give_back(&self, id: &str) -> Result<(), AllowanceStoreError> {
        lock(&self.0).retain(|slot| slot.id != id);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    weft_testkit::allowance_store_contract!((MemoryAllowances::default(), ()));
}
