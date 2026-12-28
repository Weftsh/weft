//! Each team's billing on Postgres (decision 0087). A row per team, replaced whole on each save. A team's billing
//! lock is a transaction-scoped advisory lock of its own, held by a transaction kept open until it is given back
//! (`specs/tla/PlanStanding.tla`, `specs/tla/Checkout.tla`): one whose connection is lost lets go of it with the
//! connection. `locks` holds it, and bounds who waits for it.

use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use sqlx::PgExecutor;
use weft_domain::{Discount, PlanStanding, TeamBilling, TeamId};
use weft_ports::{
    BillingOfEach, BillingStore, BillingStoreError, MOST_WAIT_FOR_BILLING, TellsOfBilling, Word,
};

use crate::locks::{Locks, NotHad, PgLock};
use crate::{PgStores, corrupt, millis, readable, timestamp};

/// The columns billing is read from, in `BillingRow`'s order.
macro_rules! billing_columns {
    () => {
        "team, customer, subscription, item, standing, quantity, period_end, ends_at_period_end, checkout, discounts"
    };
}

/// One team's billing, as the call that asks for its plan runs it.
pub(crate) const OF_TEAM: &str = concat!("SELECT ", billing_columns!(), " FROM billing WHERE team = $1");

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

pub(crate) fn unavailable(e: impl std::fmt::Display) -> BillingStoreError {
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

/// How long one waits for a team's billing lock before it is told to ask again: well within an agent's own limit on a
/// call, and within what is left of a job's lease as it is reported.
const WITHIN: Duration = Duration::from_secs(10);

/// The team's billing lock, held: whose it is, and the lock.
#[derive(Debug)]
pub struct PgBillingLock(TeamId, PgLock);

/// The team's billing lock, by `locks`' connections.
async fn take(locks: &Locks, team: &TeamId) -> Result<PgBillingLock, BillingStoreError> {
    let had = locks.take_among(&format!("billing:{team}"), MOST_WAIT_FOR_BILLING, WITHIN).await;
    had.map(|lock| PgBillingLock(team.clone(), lock)).map_err(|not_had| match not_had {
        NotHad::Busy => BillingStoreError::Busy,
        NotHad::Failed(why) => unavailable(why),
    })
}

/// `BillingStore::save_billing`, by `on`.
async fn saved(
    on: impl PgExecutor<'_>,
    held: &PgBillingLock,
    b: &TeamBilling,
) -> Result<(), BillingStoreError> {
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
    .execute(on)
    .await
    .map_err(unavailable)?;
    Ok(())
}

impl BillingStore for PgStores {
    type BillingLock = PgBillingLock;

    async fn billing(&self, team: &TeamId) -> Result<Option<TeamBilling>, BillingStoreError> {
        let row: Option<BillingRow> = sqlx::query_as(OF_TEAM)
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

    async fn billings_of(&self, teams: &[TeamId]) -> Result<BillingOfEach, BillingStoreError> {
        let ids: Vec<&str> = teams.iter().map(TeamId::as_str).collect();
        let rows: Vec<BillingRow> =
            sqlx::query_as(concat!("SELECT ", billing_columns!(), " FROM billing WHERE team = ANY($1)"))
                .bind(&ids)
                .fetch_all(&self.pool)
                .await
                .map_err(unavailable)?;
        let mut kept: BTreeMap<String, BillingRow> =
            rows.into_iter().map(|row| (row.0.clone(), row)).collect();
        let asked: BTreeSet<&TeamId> = teams.iter().collect();
        let each = asked.into_iter().map(|team| {
            // Not left out as an unread row of a list is: that would say the team never had a plan.
            (team.clone(), kept.remove(team.as_str()).map(billing).transpose())
        });
        Ok(each.collect())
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
        saved(&self.pool, held, b).await
    }

    async fn lock_billing(&self, team: &TeamId) -> Result<PgBillingLock, BillingStoreError> {
        take(&self.locks, team).await
    }

    async fn lock_billing_for_a_deploy(&self, team: &TeamId) -> Result<PgBillingLock, BillingStoreError> {
        take(&self.deploy_locks, team).await
    }

    async fn unlock_billing(&self, held: PgBillingLock) {
        held.1.give_back().await;
    }
}

/// In one transaction (`specs/tla/StepTold.tla`): a write that fails, or a control plane that stops, leaves neither the
/// billing nor the word.
impl TellsOfBilling<PgStores> for PgStores {
    async fn save_billing_telling(
        &self,
        _: &PgStores,
        held: &PgBillingLock,
        b: &TeamBilling,
        word: &Word,
    ) -> Result<(), BillingStoreError> {
        let mut tx = self.pool.begin().await.map_err(unavailable)?;
        let told = match saved(&mut *tx, held, b).await {
            Ok(()) => crate::tells::say(&mut tx, word).await.map_err(unavailable),
            refused => refused,
        };
        match told {
            Ok(()) => tx.commit().await.map_err(unavailable),
            // Asked for, not left to the drop: the team's row is locked until it is done.
            Err(why) => tx.rollback().await.map_err(unavailable).and(Err(why)),
        }
    }
}
