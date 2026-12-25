//! The key each team's id in product analytics is made with (decision 0028), in `analytics_key`: made by the migration,
//! and only read after it.

use crate::PgStores;

impl PgStores {
    /// The one key every control plane on this database makes teams' ids with. Never to be shown.
    pub async fn analytics_key(&self) -> Result<String, sqlx::Error> {
        let (key,): (String,) = sqlx::query_as("SELECT key FROM analytics_key").fetch_one(&self.pool).await?;
        Ok(key)
    }
}
