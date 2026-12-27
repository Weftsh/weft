//! Who may open a team's apps, for its servers' routing tables, in one statement however much the team has (decision
//! 0265, `crate::gathered`).

use serde::de::DeserializeOwned;
use weft_domain::network::Network;
use weft_domain::{BypassToken, Member, ProjectId, TeamId, Timestamp};
use weft_ports::ShareLinkStoreError;

use crate::bypass::bypass_columns;
use crate::gathered::{gathered, of_the_team, rows};
use crate::members::{MemberRow, member_columns};
use crate::networks::{network_columns, network_project_columns};
use crate::share_links::{revoked_and_named, revoked_columns, unavailable};
use crate::{PgStores, bypass, members, millis, networks, readable, share_links};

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

/// The team is `$1`, and the time after which a link must run out to be named is the parameter `$after`.
macro_rules! openers {
    ($after:literal) => {
        concat!(
            gathered!(
                revoked_columns!(),
                concat!("share_links WHERE ", of_the_team!(), " AND ", revoked_and_named!($after)),
                "project, id"
            ),
            ", ",
            gathered!(
                bypass_columns!(),
                concat!("bypass_tokens WHERE ", of_the_team!()),
                "project, created_at, id"
            ),
            ", ",
            gathered!(member_columns!(), "members WHERE team = $1", "login COLLATE \"C\""),
            ", ",
            gathered!(network_columns!(), "networks WHERE team = $1", "name"),
            ", ",
            gathered!(network_project_columns!(), "network_projects WHERE team = $1", "network, project"),
        )
    };
}

pub(crate) const OPENERS: &str = concat!("SELECT ", openers!("$2"));

/// One text a table, in the order `openers` selects them.
type Gathered = (Option<String>, Option<String>, Option<String>, Option<String>, Option<String>);

impl PgStores {
    /// Who may open `team`'s apps, with its revoked links that run out after `ends_after`.
    pub async fn routing_openers(
        &self,
        team: &TeamId,
        ends_after: Timestamp,
    ) -> Result<RoutingOpeners, ShareLinkStoreError> {
        let all: Gathered = sqlx::query_as(OPENERS)
            .bind(team.as_str())
            .bind(millis(ends_after))
            .fetch_one(&self.pool)
            .await
            .map_err(unavailable)?;
        read(team, &all)
    }
}

fn read(team: &TeamId, all: &Gathered) -> Result<RoutingOpeners, ShareLinkStoreError> {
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
