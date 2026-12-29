//! What `marketplace.list` shows of a team, in one statement however many services it has (decision 0265,
//! `crate::gathered`): its services with their links, its projects, and which services have their backups set up.

use std::collections::BTreeSet;

use serde_json::{Map, Value};
use weft_domain::marketplace::ListedService;
use weft_domain::{Project, ServiceId, TeamId, Timestamp};
use weft_ports::MarketplaceStoreError;

use crate::gathered::{gathered, gathered_by_name, rows};
use crate::marketplace::{ServiceRow, unavailable};
use crate::marketplace_backups::configured;
use crate::marketplace_links::linked;
use crate::projects::{project, project_columns};
use crate::{PgStores, readable};

/// A team's services, and what they are shown with, all of it the team's.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MarketplaceList {
    /// By name.
    pub services: Vec<ListedService>,
    pub projects: Vec<Project>,
    /// The services whose backups go to a bucket of the team's.
    pub backed: BTreeSet<ServiceId>,
}

/// What `ServiceRow` reads but for the password, in `ListedRow`'s order.
macro_rules! listed_columns {
    () => {
        "id, team, name, template, status, server, image, memory_mb, port, work, work_backup, work_until, detail, created_at"
    };
}
pub(crate) use listed_columns;

/// The team's services, for the tables whose rows are looked up by theirs.
macro_rules! of_its_services {
    () => {
        "service = ANY (ARRAY(SELECT id FROM marketplace_services WHERE team = $1))"
    };
}

/// The team is `$1`. Neither a service's password nor the key of a bucket is asked for.
pub(crate) const LIST: &str = concat!(
    "SELECT ",
    gathered!(listed_columns!(), "marketplace_services WHERE team = $1", "name"),
    ", ",
    gathered!(
        "service, project, target",
        concat!("marketplace_links WHERE ", of_its_services!()),
        "service, project, target"
    ),
    ", ",
    gathered_by_name!(project_columns!(), "projects WHERE team = $1", "o.name"),
    ", ",
    gathered!(
        "service",
        concat!("marketplace_backup_config WHERE team = $1 AND ", of_its_services!()),
        "service"
    ),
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
    i64,
);

/// One text a table, in the order `LIST` selects them.
type Gathered = (Option<String>, Option<String>, Option<String>, Option<String>);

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
        sealed_password,
        detail,
        created_at,
    }
}

impl PgStores {
    /// What `team`'s list of services is made of, as it all stood at one moment, work past its end at `now` over.
    pub async fn marketplace_list(
        &self,
        team: &TeamId,
        now: Timestamp,
    ) -> Result<MarketplaceList, MarketplaceStoreError> {
        let (services, links, projects, backed): Gathered =
            sqlx::query_as(LIST).bind(team.as_str()).fetch_one(&self.pool).await.map_err(unavailable)?;
        let services: Vec<ListedRow> = rows(services.as_deref()).map_err(unavailable)?;
        let services = services.into_iter().map(without_password).collect();
        let links = rows(links.as_deref()).map_err(unavailable)?;
        let projects: Vec<Map<String, Value>> = rows(projects.as_deref()).map_err(unavailable)?;
        let as_it_stands = |mut service: weft_domain::marketplace::MarketplaceService| {
            service.settle(now);
            service.into()
        };
        Ok(MarketplaceList {
            services: linked(services, links).into_iter().map(as_it_stands).collect(),
            projects: readable(&projects, project),
            backed: configured(rows(backed.as_deref()).map_err(unavailable)?),
        })
    }
}

#[cfg(test)]
#[path = "marketplace_list_tests.rs"]
mod tests;
