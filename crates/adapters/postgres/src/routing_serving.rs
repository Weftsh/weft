//! What a team's apps serve, for its servers' routing tables, as one statement gathers it with the rest of a table
//! (decision 0265, `routing_look.rs`).

use serde::de::DeserializeOwned;
use weft_domain::marketplace::MarketplaceService;
use weft_domain::{ProjectId, ServerApps, ServerId, ServiceId, Timestamp};
use weft_ports::{DeploymentStoreError, PublishedName, Routed};

use crate::app_states::WordRow;
use crate::deployments_row::{Row, routed, unavailable};
use crate::gathered::rows;
use crate::marketplace_list::listed;
use crate::routing_look::Texts;
use crate::{app_states, corrupt, published_names, readable, timestamp};

/// What a team's apps serve, all of it the team's.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RoutingServing {
    /// What each project asked about routes, in the order they were asked about (`DeploymentStore::routed`).
    pub routed: Vec<Routed>,
    /// The team's published names (`PublishedNameStore::published_names_of`).
    pub names: Vec<PublishedName>,
    /// What its servers last said of their apps; nothing for a team with no spread.
    pub words: Vec<ServerApps>,
    pub services: RoutingServices,
}

/// A team's services, as far as its servers' tables say anything of them.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RoutingServices {
    /// By name, each with its links and with nothing where its password is.
    pub services: Vec<MarketplaceService>,
    /// The deleted services that a server has yet to remove (`GoneServices::to_remove`), by id.
    pub gone: Vec<(ServiceId, ServerId)>,
    /// When the bucket was last configured of each service with a backup or a restore in hand, by id; and, for one that goes
    /// to the team's own, when the team connected that, `None` where it has none.
    pub buckets: Vec<(ServiceId, Timestamp, Option<Timestamp>)>,
}

/// One text a table, in the order `serving!` selects them (`routing_look.rs`).
pub(crate) type Gathered = (
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
);

pub(crate) fn taken(texts: &mut Texts<'_>) -> Result<Gathered, sqlx::Error> {
    Ok((
        texts.next()?,
        texts.next()?,
        texts.next()?,
        texts.next()?,
        texts.next()?,
        texts.next()?,
        texts.next()?,
        texts.next()?,
    ))
}

/// What `projects` serve. The statement asks by team: the builds and productions of a project that is not among them are
/// left out here.
pub(crate) fn read(projects: &[ProjectId], all: &Gathered) -> Result<RoutingServing, DeploymentStoreError> {
    let (ready, production, words, services, links, gone, buckets, names) = all;
    Ok(RoutingServing {
        routed: routed(projects, of::<Row>(ready.as_deref())?, of(production.as_deref())?),
        names: published_names::read(of::<published_names::Row>(names.as_deref())?),
        words: app_states::words(of::<WordRow>(words.as_deref())?),
        services: RoutingServices {
            services: listed(services.as_deref(), links.as_deref()).map_err(unavailable)?,
            gone: readable(of(gone.as_deref())?, read_gone),
            buckets: readable(of(buckets.as_deref())?, read_bucket),
        },
    })
}

fn read_gone((service, server): (String, String)) -> Result<(ServiceId, ServerId), String> {
    let unread = |what| corrupt("marketplace_gone", what);
    Ok((ServiceId::parse(&service).map_err(unread)?, ServerId::parse(&server).map_err(unread)?))
}

fn read_bucket(
    (service, at, teams): (String, i64, Option<i64>),
) -> Result<(ServiceId, Timestamp, Option<Timestamp>), String> {
    let service = ServiceId::parse(&service).map_err(|e| corrupt("marketplace_backup_config", e))?;
    Ok((service, timestamp(at), teams.map(timestamp)))
}

/// A table's rows, of its text.
fn of<R: DeserializeOwned>(gathered: Option<&str>) -> Result<Vec<R>, DeploymentStoreError> {
    rows(gathered).map_err(unavailable)
}

#[cfg(test)]
#[path = "routing_serving_tests.rs"]
mod tests;
