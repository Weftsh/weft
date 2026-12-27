//! Who may open a team's apps, for its servers' routing tables, as one statement gathers it with the rest of a
//! table (decision 0265, `routing_look.rs`).

use serde::de::DeserializeOwned;
use weft_domain::network::Network;
use weft_domain::{BypassToken, Member, ProjectId, TeamId};
use weft_ports::ShareLinkStoreError;

use crate::gathered::rows;
use crate::members::MemberRow;
use crate::routing_look::Texts;
use crate::share_links::unavailable;
use crate::{bypass, members, networks, readable, share_links};

/// Who may open a team's apps, all of it the team's. What names a project may name one that was taken down, or that does
/// not read back: whoever makes a table leaves those out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RoutingOpeners {
    /// The revoked share links that a table names still (`ShareLinkStore::revoked`).
    pub revoked: Vec<(ProjectId, String)>,
    pub bypass: Vec<(ProjectId, BypassToken)>,
    pub members: Vec<Member>,
    /// Each with all its projects.
    pub networks: Vec<Network>,
}

/// One text a table, in the order `openers!` selects them (`routing_look.rs`).
pub(crate) type Gathered = (Option<String>, Option<String>, Option<String>, Option<String>, Option<String>);

pub(crate) fn taken(texts: &mut Texts<'_>) -> Result<Gathered, sqlx::Error> {
    Ok((texts.next()?, texts.next()?, texts.next()?, texts.next()?, texts.next()?))
}

pub(crate) fn read(team: &TeamId, all: &Gathered) -> Result<RoutingOpeners, ShareLinkStoreError> {
    let (revoked, tokens, people, named, projects) = all;
    Ok(RoutingOpeners {
        revoked: readable(of(revoked.as_deref())?, share_links::revoked),
        bypass: readable(of::<bypass::Row>(tokens.as_deref())?, bypass::read),
        members: readable(of::<MemberRow>(people.as_deref())?, members::member),
        networks: networks::assemble(team, of(named.as_deref())?, of(projects.as_deref())?),
    })
}

/// A table's rows, of its text.
fn of<R: DeserializeOwned>(gathered: Option<&str>) -> Result<Vec<R>, ShareLinkStoreError> {
    rows(gathered).map_err(unavailable)
}

#[cfg(test)]
#[path = "routing_openers_tests.rs"]
mod tests;
