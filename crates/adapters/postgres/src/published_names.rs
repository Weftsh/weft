//! At which addresses Weft's names are published (decision 0210): a row each.

use std::collections::BTreeSet;

use weft_domain::TeamId;
use weft_ports::{PublishedName, PublishedNameStore, ServerStoreError};

use crate::{PgStores, corrupt, readable};

fn unavailable(error: impl std::fmt::Display) -> ServerStoreError {
    ServerStoreError::Unavailable(error.to_string())
}

pub(crate) type Row = (String, String, Vec<String>);

macro_rules! columns {
    () => {
        "name, team, addresses"
    };
}
pub(crate) use columns as published_name_columns;

pub(crate) fn read(rows: Vec<Row>) -> Vec<PublishedName> {
    readable(rows, |(name, team, said)| {
        let team = TeamId::parse(&team).map_err(|e| corrupt("published_names", e))?;
        let mut addresses = BTreeSet::new();
        for address in said {
            addresses.insert(address.parse().map_err(|e| corrupt("published_names", e))?);
        }
        Ok::<_, String>(PublishedName { name, team, addresses })
    })
}

impl PublishedNameStore for PgStores {
    async fn published_names(&self) -> Result<Vec<PublishedName>, ServerStoreError> {
        let rows = sqlx::query_as(concat!(
            "SELECT ",
            columns!(),
            " FROM published_names ORDER BY name COLLATE \"C\", team COLLATE \"C\""
        ));
        rows.fetch_all(&self.pool).await.map(read).map_err(unavailable)
    }

    async fn published_names_of(&self, team: &TeamId) -> Result<Vec<PublishedName>, ServerStoreError> {
        let rows = sqlx::query_as(concat!(
            "SELECT ",
            columns!(),
            " FROM published_names WHERE team = $1 ORDER BY name COLLATE \"C\""
        ));
        rows.bind(team.as_str()).fetch_all(&self.pool).await.map(read).map_err(unavailable)
    }

    /// Under one lock, so that two control planes that write the same names in another order never wait for each other.
    async fn record_published(
        &self,
        kept: &[PublishedName],
        gone: &[(TeamId, String)],
    ) -> Result<(), ServerStoreError> {
        let mut tx = self.pool.begin().await.map_err(unavailable)?;
        sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended('published_names', 0))")
            .execute(&mut *tx)
            .await
            .map_err(unavailable)?;
        let (teams, names): (Vec<&str>, Vec<&str>) =
            gone.iter().map(|(team, name)| (team.as_str(), name.as_str())).unzip();
        sqlx::query(
            "DELETE FROM published_names WHERE team = ANY($1::text[]) \
             AND (team, name) IN (SELECT team, name FROM unnest($1::text[], $2::text[]) AS gone (team, name))",
        )
        .bind(teams)
        .bind(names)
        .execute(&mut *tx)
        .await
        .map_err(unavailable)?;
        // One statement however many names: each one's addresses as one text, since an array of arrays has to be square.
        let names: Vec<&str> = kept.iter().map(|kept| kept.name.as_str()).collect();
        let teams: Vec<&str> = kept.iter().map(|kept| kept.team.as_str()).collect();
        let addresses: Vec<String> = kept
            .iter()
            .map(|kept| kept.addresses.iter().map(ToString::to_string).collect::<Vec<_>>().join(","))
            .collect();
        sqlx::query(
            "INSERT INTO published_names (name, team, addresses) \
             SELECT name, team, string_to_array(addresses, ',') \
             FROM unnest($1::text[], $2::text[], $3::text[]) AS kept (name, team, addresses) \
             ON CONFLICT (team, name) DO UPDATE SET addresses = EXCLUDED.addresses",
        )
        .bind(names)
        .bind(teams)
        .bind(addresses)
        .execute(&mut *tx)
        .await
        .map_err(unavailable)?;
        tx.commit().await.map_err(unavailable)
    }
}
