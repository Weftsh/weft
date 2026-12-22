//! Each team's billing on Postgres (decision 0087). A row per team, replaced whole on each save. A team's billing
//! lock is a transaction-scoped advisory lock of its own, held by a transaction kept open until it is given back
//! (`specs/tla/PlanStanding.tla`, `specs/tla/Checkout.tla`): one whose connection is lost lets go of it with the
//! connection.

use weft_domain::{Discount, PlanStanding, TeamBilling, TeamId};
use weft_ports::{BillingStore, BillingStoreError, TellsOfPlans, Word};

use crate::locks::PgLock;
use crate::{PgStores, corrupt, millis, readable, timestamp};

/// The columns billing is read from, in `BillingRow`'s order.
macro_rules! billing_columns {
    () => {
        "team, customer, subscription, item, standing, quantity, period_end, ends_at_period_end, checkout, discounts"
    };
}

type BillingRow = (
    String,
    Option<String>,
    Option<String>,
    Option<String>,
    String,
    i64,
    Option<i64>,
    bool,
    Option<String>,
    String,
);

fn unavailable(e: impl std::fmt::Display) -> BillingStoreError {
    BillingStoreError::Unavailable(e.to_string())
}

fn billing(
    (
        team,
        customer,
        subscription,
        item,
        standing,
        quantity,
        period_end,
        ends_at_period_end,
        checkout,
        discounts,
    ): BillingRow,
) -> Result<TeamBilling, BillingStoreError> {
    let bad = |e: &dyn std::fmt::Display| unavailable(corrupt("billing", e));
    Ok(TeamBilling {
        team: TeamId::parse(&team).map_err(|e| bad(&e))?,
        customer,
        subscription,
        item,
        standing: PlanStanding::parse(&standing).ok_or_else(|| bad(&standing))?,
        quantity: u64::try_from(quantity).map_err(|e| bad(&e))?,
        period_end: period_end.map(timestamp),
        ends_at_period_end,
        checkout,
        discounts: serde_json::from_str::<Vec<Discount>>(&discounts).map_err(|e| bad(&e))?,
    })
}

/// What a team's billing lock is known by.
fn lock_of(team: &TeamId) -> String {
    format!("billing:{team}")
}

/// Keeps `b` over what was kept of its team, for whoever holds its billing lock.
async fn keep<'e>(
    to: impl sqlx::PgExecutor<'e>,
    held: &PgLock,
    b: &TeamBilling,
) -> Result<(), BillingStoreError> {
    if !held.is(&lock_of(&b.team)) {
        return Err(unavailable("another team's billing lock is held"));
    }
    sqlx::query(concat!(
        "INSERT INTO billing (",
        billing_columns!(),
        ") VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10) ON CONFLICT (team) DO UPDATE SET \
         customer = $2, subscription = $3, item = $4, standing = $5, quantity = $6, period_end = $7, \
         ends_at_period_end = $8, checkout = $9, discounts = $10"
    ))
    .bind(b.team.as_str())
    .bind(&b.customer)
    .bind(&b.subscription)
    .bind(&b.item)
    .bind(b.standing.as_str())
    .bind(i64::try_from(b.quantity).unwrap_or(i64::MAX))
    .bind(b.period_end.map(millis))
    .bind(b.ends_at_period_end)
    .bind(&b.checkout)
    .bind(serde_json::to_string(&b.discounts).map_err(unavailable)?)
    .execute(to)
    .await
    .map_err(unavailable)?;
    Ok(())
}

impl TellsOfPlans<PgStores> for PgStores {
    async fn move_plan(
        &self,
        _activity: &Self,
        held: &PgLock,
        billing: &TeamBilling,
        word: &Word,
    ) -> Result<(), BillingStoreError> {
        let mut tx = self.pool.begin().await.map_err(unavailable)?;
        let kept = match keep(&mut *tx, held, billing).await {
            Ok(()) => crate::tells::say(&mut tx, word).await.map_err(unavailable),
            refused => refused,
        };
        if let Err(error) = kept {
            tx.rollback().await.map_err(unavailable)?;
            return Err(error);
        }
        tx.commit().await.map_err(unavailable)
    }
}

impl BillingStore for PgStores {
    type BillingLock = PgLock;

    async fn billing(&self, team: &TeamId) -> Result<Option<TeamBilling>, BillingStoreError> {
        let row: Option<BillingRow> =
            sqlx::query_as(concat!("SELECT ", billing_columns!(), " FROM billing WHERE team = $1"))
                .bind(team.as_str())
                .fetch_optional(&self.pool)
                .await
                .map_err(unavailable)?;
        row.map(billing).transpose()
    }

    async fn billings(&self) -> Result<Vec<TeamBilling>, BillingStoreError> {
        let rows: Vec<BillingRow> = sqlx::query_as(concat!(
            "SELECT ",
            billing_columns!(),
            " FROM billing WHERE subscription IS NOT NULL ORDER BY team"
        ))
        .fetch_all(&self.pool)
        .await
        .map_err(unavailable)?;
        Ok(readable(rows, billing))
    }

    async fn billing_for_customer(&self, customer: &str) -> Result<Option<TeamBilling>, BillingStoreError> {
        let row: Option<BillingRow> =
            sqlx::query_as(concat!("SELECT ", billing_columns!(), " FROM billing WHERE customer = $1"))
                .bind(customer)
                .fetch_optional(&self.pool)
                .await
                .map_err(unavailable)?;
        row.map(billing).transpose()
    }

    async fn save_billing(&self, held: &PgLock, b: &TeamBilling) -> Result<(), BillingStoreError> {
        keep(&self.pool, held, b).await
    }

    async fn lock_billing(&self, team: &TeamId) -> Result<PgLock, BillingStoreError> {
        self.locks.take(&lock_of(team)).await.map_err(unavailable)
    }

    async fn unlock_billing(&self, held: PgLock) {
        held.give_back().await;
    }
}
