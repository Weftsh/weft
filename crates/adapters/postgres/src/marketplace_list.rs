//! What `marketplace.list` shows of a team, in one statement however many services it has (decision 0265,
//! `crate::gathered`): its services with their links, its projects, which services have their backups set up, the bucket
//! it has connected, and when each of its servers last called.

use std::collections::BTreeMap;

use serde_json::{Map, Value};
use weft_domain::marketplace::{BackupsTo, ListedService, MarketplaceService};
use weft_domain::{BucketPlace, Project, ServerId, ServiceId, TeamId, Timestamp};
use weft_ports::MarketplaceStoreError;

use crate::gathered::{gathered, gathered_by_name, rows};
use crate::marketplace::{ServiceRow, unavailable};
use crate::marketplace_backups::{configured, configured_columns};
use crate::marketplace_links::linked;
use crate::projects::{project, project_columns};
use crate::{PgStores, readable, timestamp};

/// A team's services, and what they are shown with, all of it the team's.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MarketplaceList {
    /// By name.
    pub services: Vec<ListedService>,
    pub projects: Vec<Project>,
    /// Where the backups go of each service that has a bucket for them.
    pub backed: BTreeMap<ServiceId, BackupsTo>,
    /// The bucket the team has connected.
    pub bucket: Option<BucketPlace>,
    /// When each of the team's servers last called.
    pub called: BTreeMap<ServerId, Timestamp>,
}

/// What `ServiceRow` reads but for the password, in `ListedRow`'s order.
macro_rules! listed_columns {
    () => {
        "id, team, name, template, status, server, image, memory_mb, port, work, work_backup, work_until, \
         last_work, last_redeploy, detail, created_at"
    };
}
pub(crate) use listed_columns;

/// The team's services, for the tables whose rows are looked up by theirs.
macro_rules! of_its_services {
    () => {
        "service = ANY (ARRAY(SELECT id FROM marketplace_services WHERE team = $1))"
    };
}
pub(crate) use of_its_services;

/// The team's services without their passwords, and their links: the two texts `listed` reads.
macro_rules! services_and_links {
    () => {
        concat!(
            $crate::gathered::gathered!(
                $crate::marketplace_list::listed_columns!(),
                "marketplace_services WHERE team = $1",
                "name"
            ),
            ", ",
            $crate::gathered::gathered!(
                "service, project, target",
                concat!("marketplace_links WHERE ", $crate::marketplace_list::of_its_services!()),
                "service, project, target"
            ),
        )
    };
}
pub(crate) use services_and_links;

/// The team is `$1`. Neither a service's password nor the key of a bucket is asked for.
pub(crate) const LIST: &str = concat!(
    "SELECT ",
    services_and_links!(),
    ", ",
    gathered_by_name!(project_columns!(), "projects WHERE team = $1", "o.name"),
    ", ",
    gathered!(
        configured_columns!(),
        concat!("marketplace_backup_config WHERE team = $1 AND ", of_its_services!()),
        "service"
    ),
    ", ",
    gathered!("endpoint, region, bucket, prefix", "storage_connections WHERE team = $1", "team"),
    ", ",
    gathered!("id, last_seen", "servers WHERE team = $1", "id"),
);

type ListedRow = (
    String,
    String,
    String,
    String,
    String,
    Option<String>,
    Option<String>,
    Option<i64>,
    Option<i32>,
    Option<String>,
    Option<String>,
    Option<i64>,
    Option<String>,
    Option<bool>,
    Option<String>,
    i64,
);

/// One text a table, in the order `LIST` selects them.
type Gathered =
    (Option<String>, Option<String>, Option<String>, Option<String>, Option<String>, Option<String>);

/// The row its reader takes, with nothing where the password is.
fn without_password(
    (
        id,
        team,
        name,
        template,
        status,
        server,
        image,
        memory_mb,
        port,
        work,
        work_backup,
        work_until,
        last_work,
        last_redeploy,
        detail,
        created_at,
    ): ListedRow,
) -> ServiceRow {
    let sealed_password = Vec::new();
    ServiceRow {
        id,
        team,
        name,
        template,
        status,
        server,
        image,
        memory_mb,
        port,
        work,
        work_backup,
        work_until,
        last_work,
        last_redeploy,
        sealed_password,
        detail,
        created_at,
    }
}

/// The services in the texts of `services_and_links!`, each with its links and with nothing where its password is.
pub(crate) fn listed(
    services: Option<&str>,
    links: Option<&str>,
) -> Result<Vec<MarketplaceService>, serde_json::Error> {
    let services: Vec<ListedRow> = rows(services)?;
    Ok(linked(services.into_iter().map(without_password).collect(), rows(links)?))
}

impl PgStores {
    /// What `team`'s list of services is made of, as it all stood at one moment, work past its end at `now` over.
    pub async fn marketplace_list(
        &self,
        team: &TeamId,
        now: Timestamp,
    ) -> Result<MarketplaceList, MarketplaceStoreError> {
        let (services, links, projects, backed, bucket, called): Gathered =
            sqlx::query_as(LIST).bind(team.as_str()).fetch_one(&self.pool).await.map_err(unavailable)?;
        let services = listed(services.as_deref(), links.as_deref()).map_err(unavailable)?;
        let projects: Vec<Map<String, Value>> = rows(projects.as_deref()).map_err(unavailable)?;
        let bucket: Vec<(String, String, String, String)> = rows(bucket.as_deref()).map_err(unavailable)?;
        let place = |(endpoint, region, bucket, prefix): (String, String, String, String)| {
            BucketPlace::parse(&endpoint, &region, &bucket, Some(&prefix))
        };
        let called: Vec<(String, i64)> = rows(called.as_deref()).map_err(unavailable)?;
        let at = |(id, at): (String, i64)| Some((ServerId::parse(&id).ok()?, timestamp(at)));
        let as_it_stands = |mut service: MarketplaceService| {
            service.settle(now);
            service.into()
        };
        Ok(MarketplaceList {
            services: services.into_iter().map(as_it_stands).collect(),
            projects: readable(&projects, project),
            backed: configured(rows(backed.as_deref()).map_err(unavailable)?),
            bucket: readable(bucket, place).pop(),
            called: called.into_iter().filter_map(at).collect(),
        })
    }
}

#[cfg(test)]
#[path = "marketplace_list_tests.rs"]
mod tests;
