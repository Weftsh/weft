//! What a team's apps serve, for its servers' routing tables, as one statement gathers it with the rest of a table
//! (decision 0265, `routing_look.rs`).

use serde::de::DeserializeOwned;
use weft_domain::{ProjectId, ServerApps};
use weft_ports::{DeploymentStoreError, PublishedName, Routed};

use crate::app_states::WordRow;
use crate::deployments_row::{Row, routed, unavailable};
use crate::gathered::rows;
use crate::routing_look::Texts;
use crate::{app_states, published_names};

/// What a team's apps serve, all of it the team's.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RoutingServing {
    /// What each project asked about routes, in the order they were asked about (`DeploymentStore::routed`).
    pub routed: Vec<Routed>,
    /// The team's published names (`PublishedNameStore::published_names_of`).
    pub names: Vec<PublishedName>,
    /// What its servers last said of their apps; nothing for a team with no spread.
    pub words: Vec<ServerApps>,
}

/// One text a table, in the order `serving!` selects them (`routing_look.rs`).
pub(crate) type Gathered = (Option<String>, Option<String>, Option<String>, Option<String>);

pub(crate) fn taken(texts: &mut Texts<'_>) -> Result<Gathered, sqlx::Error> {
    Ok((texts.next()?, texts.next()?, texts.next()?, texts.next()?))
}

/// What `projects` serve. The statement asks by team: the builds and productions of a project that is not among them are
/// left out here.
pub(crate) fn read(projects: &[ProjectId], all: &Gathered) -> Result<RoutingServing, DeploymentStoreError> {
    let (ready, production, words, names) = all;
    Ok(RoutingServing {
        routed: routed(projects, of::<Row>(ready.as_deref())?, of(production.as_deref())?),
        names: published_names::read(of::<published_names::Row>(names.as_deref())?),
        words: app_states::words(of::<WordRow>(words.as_deref())?),
    })
}

/// A table's rows, of its text.
fn of<R: DeserializeOwned>(gathered: Option<&str>) -> Result<Vec<R>, DeploymentStoreError> {
    rows(gathered).map_err(unavailable)
}

#[cfg(test)]
#[path = "routing_serving_tests.rs"]
mod tests;
