//! `CloudStore` on Postgres: one account per provider, and the servers created in them.

use weft_domain::{CloudAccount, CloudKind, CloudServer, ServerId};
use weft_ports::{CloudStore, CloudStoreError};

use crate::{PgStores, corrupt, millis, timestamp};

fn unavailable(error: impl std::fmt::Display) -> CloudStoreError {
    CloudStoreError::Unavailable(error.to_string())
}

fn kind(text: &str, table: &str) -> Result<CloudKind, CloudStoreError> {
    CloudKind::parse(text).map_err(|e| unavailable(corrupt(table, &e)))
}

type AccountRow = (String, String, i32, Vec<u8>, i64);
type ServerRow = (String, String, String, String, i64);

impl CloudStore for PgStores {
    async fn connect(&self, account: CloudAccount) -> Result<(), CloudStoreError> {
        sqlx::query(
            "INSERT INTO cloud_accounts (provider, region, max_servers, sealed_token, created_at) \
             VALUES ($1, $2, $3, $4, $5) ON CONFLICT (provider) DO UPDATE SET region = $2, max_servers = $3, \
             sealed_token = $4, created_at = $5",
        )
        .bind(account.kind.as_str())
        .bind(&account.region)
        .bind(i32::try_from(account.max_servers).unwrap_or(i32::MAX))
        .bind(&account.sealed_token)
        .bind(millis(account.created_at))
        .execute(&self.pool)
        .await
        .map_err(unavailable)?;
        Ok(())
    }

    async fn accounts(&self) -> Result<Vec<CloudAccount>, CloudStoreError> {
        let rows: Vec<AccountRow> = sqlx::query_as(
            "SELECT provider, region, max_servers, sealed_token, created_at FROM cloud_accounts ORDER BY provider",
        )
        .fetch_all(&self.pool)
        .await
        .map_err(unavailable)?;
        rows.into_iter()
            .map(|(provider, region, max_servers, sealed_token, created_at)| {
                Ok(CloudAccount {
                    kind: kind(&provider, "cloud_accounts")?,
                    region,
                    max_servers: u32::try_from(max_servers).unwrap_or(0),
                    sealed_token,
                    created_at: timestamp(created_at),
                })
            })
            .collect()
    }

    async fn disconnect(&self, kind: CloudKind) -> Result<bool, CloudStoreError> {
        let gone = sqlx::query("DELETE FROM cloud_accounts WHERE provider = $1")
            .bind(kind.as_str())
            .execute(&self.pool)
            .await
            .map_err(unavailable)?;
        Ok(gone.rows_affected() > 0)
    }

    async fn created(&self, server: CloudServer) -> Result<(), CloudStoreError> {
        sqlx::query("INSERT INTO cloud_servers (id, provider, machine, region, created_at) VALUES ($1, $2, $3, $4, $5)")
            .bind(server.id.as_str())
            .bind(server.kind.as_str())
            .bind(&server.machine)
            .bind(&server.region)
            .bind(millis(server.created_at))
            .execute(&self.pool)
            .await
            .map_err(unavailable)?;
        Ok(())
    }

    async fn servers(&self) -> Result<Vec<CloudServer>, CloudStoreError> {
        let rows: Vec<ServerRow> =
            sqlx::query_as("SELECT id, provider, machine, region, created_at FROM cloud_servers ORDER BY id")
                .fetch_all(&self.pool)
                .await
                .map_err(unavailable)?;
        rows.into_iter()
            .map(|(id, provider, machine, region, created_at)| {
                Ok(CloudServer {
                    id: ServerId::parse(&id).map_err(|e| unavailable(corrupt("cloud_servers", &e)))?,
                    kind: kind(&provider, "cloud_servers")?,
                    machine,
                    region,
                    created_at: timestamp(created_at),
                })
            })
            .collect()
    }

    async fn forget(&self, server: &ServerId) -> Result<bool, CloudStoreError> {
        let gone = sqlx::query("DELETE FROM cloud_servers WHERE id = $1")
            .bind(server.as_str())
            .execute(&self.pool)
            .await
            .map_err(unavailable)?;
        Ok(gone.rows_affected() > 0)
    }
}
