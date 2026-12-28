//! Setting how much memory a project's production and its previews get (decision 0257), and refusing more than any server
//! could hold (decision 1878).

use std::cmp::Reverse;
use std::fmt;

use weft_domain::memory_moves::NewServerMemory;
use weft_domain::{
    CloudKind, MemoryFigure, MemoryFigures, Project, ServerId, ServerRecord, Standing, TeamId,
};
use weft_ports::{Clock, CloudStore, CloudStoreError, ComputeProvider, Ids, ProjectStore, Sealer};

use crate::clouds::Clouds;
use crate::new_server::Adds;
use crate::projects::{ProjectError, Projects};

/// More memory than any server of the team has, or would have that Weft adds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TooMuchMemory {
    asked_mb: u64,
    /// The largest server there is, and what it has.
    largest: ServerId,
    has_mb: u64,
    /// What a server has that Weft would add, where it adds any.
    new: Option<NewServerMemory>,
}

impl fmt::Display for TooMuchMemory {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Self { asked_mb, largest, has_mb, new } = self;
        write!(
            f,
            "{asked_mb} MB is more than any of your servers has (the largest, {largest}, has {has_mb} MB)"
        )?;
        new.map_or(Ok(()), |new| write!(f, ", and the servers Weft makes in this account {}", new.have()))
    }
}

impl<S: CloudStore, X: Sealer + ?Sized, I: Ids + ?Sized, C: Clock + ?Sized> Clouds<'_, S, X, I, C> {
    /// Why the team, whose servers `records` are, could give no app the most of `asked`: every server that is not removed
    /// counts, whatever its labels, and the one the autoscaler would add (`Clouds::next_server`). None where one could,
    /// and where that cannot be told: no server yet, one that has not said its memory, a provider that does not answer.
    /// The provider is asked only where none of the servers there are could.
    pub async fn too_much_memory<'p, P: ComputeProvider + 'p>(
        &self,
        asked: &[MemoryFigure],
        records: &[ServerRecord],
        provider_for: impl Fn(CloudKind) -> Option<&'p P>,
    ) -> Result<Option<TooMuchMemory>, CloudStoreError> {
        let Some(asked_mb) = asked.iter().filter_map(|figure| figure.stored()).max().map(u64::from) else {
            return Ok(None);
        };
        let there = records.iter().filter(|record| record.standing != Standing::Retired);
        let said: Option<Vec<_>> = there.map(|record| Some((record.memory_mb?, &record.id))).collect();
        let largest = said.and_then(|all| all.into_iter().max_by_key(|(mb, id)| (*mb, Reverse(*id))));
        let Some((has_mb, largest)) = largest.filter(|(has_mb, _)| asked_mb > *has_mb) else {
            return Ok(None);
        };
        let new = match self.adds(records, provider_for).await? {
            Adds::Unknown => return Ok(None),
            Adds::Server(new) if asked_mb <= new.megabytes() => return Ok(None),
            Adds::Server(new) => Some(new),
            Adds::Nothing => None,
        };
        Ok(Some(TooMuchMemory { asked_mb, largest: largest.clone(), has_mb, new }))
    }
}

impl<S: ProjectStore, I: Ids + ?Sized, C: Clock + ?Sized> Projects<'_, S, I, C> {
    /// Changes how much memory the project's previews and production get from the next deploy of each, one left out kept;
    /// and what both were just before.
    pub async fn set_memory(
        &self,
        team: &TeamId,
        name: &str,
        previews: Option<MemoryFigure>,
        production: Option<MemoryFigure>,
    ) -> Result<(Project, MemoryFigures), ProjectError> {
        let mut before = MemoryFigures::default();
        let project = self
            .change(team, name, |settings| {
                before = settings.memory;
                settings.memory = MemoryFigures {
                    previews: previews.unwrap_or(before.previews),
                    production: production.unwrap_or(before.production),
                };
                Ok(())
            })
            .await?;
        Ok((project, before))
    }
}

#[cfg(test)]
#[path = "memory_set_tests.rs"]
mod tests;
