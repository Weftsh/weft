//! Each team's billing on Postgres (decision 0087). A row per team, replaced whole on each save. A team's billing
//! lock is a transaction-scoped advisory lock of its own, held by a transaction kept open until it is given back
//! (`specs/tla/PlanStanding.tla`, `specs/tla/Checkout.tla`): one whose connection is lost lets go of it with the
//! connection. Only one that holds it has a connection of the pool for it: the rest of this control plane wait their
//! turn in memory (`turns`), and the one whose turn it is asks Postgres again and again while another control plane
//! holds it.

use std::time::Duration;

use weft_domain::{Discount, PlanStanding, TeamBilling, TeamId};
use weft_ports::{BillingStore, BillingStoreError};

use crate::turns::Turn;
use crate::{PgStores, corrupt, millis, timestamp};

/// How long until a lock another control plane holds is asked for again.
const ASK_AGAIN_IN: Duration = Duration::from_millis(50);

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

type Tx = sqlx::Transaction<'static, sqlx::Postgres>;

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

/// The team's billing lock, held: whose it is, the transaction that holds it, and the turn it was had in, over once the
/// transaction is.
pub struct PgBillingLock(TeamId, Tx, Turn);

impl PgStores {
    /// The transaction that holds `team`'s billing lock, asked for until no other control plane holds it. A try that did
    /// not get it keeps no connection until the next.
    async fn billing_locked(&self, team: &TeamId) -> Result<Tx, BillingStoreError> {
        loop {
            let mut tx = self.pool.begin().await.map_err(unavailable)?;
            let ours =
                sqlx::query_scalar("SELECT pg_try_advisory_xact_lock(hashtextextended('billing:' || $1, 0))")
                    .bind(team.as_str())
                    .fetch_one(&mut *tx)
                    .await
                    .map_err(unavailable)?;
            if ours {
                return Ok(tx);
            }
            tx.rollback().await.map_err(unavailable)?;
            tokio::time::sleep(ASK_AGAIN_IN).await;
        }
    }
}

impl std::fmt::Debug for PgBillingLock {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PgBillingLock").finish_non_exhaustive()
    }
}

impl BillingStore for PgStores {
    type BillingLock = PgBillingLock;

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
        rows.into_iter().map(billing).collect()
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

    async fn save_billing(&self, held: &PgBillingLock, b: &TeamBilling) -> Result<(), BillingStoreError> {
        if held.0 != b.team {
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
        .execute(&self.pool)
        .await
        .map_err(unavailable)?;
        Ok(())
    }

    async fn lock_billing(&self, team: &TeamId) -> Result<PgBillingLock, BillingStoreError> {
        let locked = async {
            let turn = self.billing_turns.take(team).await.ok_or(BillingStoreError::Busy)?;
            Ok(PgBillingLock(team.clone(), self.billing_locked(team).await?, turn))
        };
        let within = tokio::time::timeout(self.billing_turns.within, locked).await;
        within.unwrap_or(Err(BillingStoreError::Busy))
    }

    /// A rollback that cannot be sent leaves the connection to be closed, which lets go of the lock as well: there
    /// is nothing to tell.
    async fn unlock_billing(&self, held: PgBillingLock) {
        let PgBillingLock(_, tx, turn) = held;
        let _ = tx.rollback().await;
        // Not before, or the next would ask for a lock that is still held.
        drop(turn);
    }
}
