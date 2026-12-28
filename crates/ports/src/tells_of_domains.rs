//! What a team is told of a domain that leaves it for the team that proved it its own (decision 0182), written with the
//! step that moves it (`specs/tla/StepTold.tla`). Written after it, a store that failed in between left the domain moved
//! and the team it left never told why it stopped working: adding it again finds nothing left to move.

use std::future::Future;

use weft_domain::{CustomDomain, ProjectId};

use crate::{DomainStore, DomainStoreError, Word};

/// A domain moved with the word that tells of it, by the store that keeps the domains. `A` is the activity log, which
/// it keeps too.
///
/// `move_to_telling` moves a domain as `DomainStore::move_to` does, by the same rules, and writes `word`, which is of
/// the team of `from`, in the same step, both or neither: a domain that does not move tells nobody, so of two teams
/// that take it at once one alone has it and one word is written, and a word that cannot be written leaves the domain
/// where it was. There is no word where the project that held the domain no longer exists: nobody is left to tell.
pub trait TellsOfDomains<A: ?Sized>: DomainStore {
    fn move_to_telling(
        &self,
        activity: &A,
        domain: &CustomDomain,
        from: &ProjectId,
        to: &ProjectId,
        word: Option<&Word>,
    ) -> impl Future<Output = Result<bool, DomainStoreError>> + Send;
}
