//! Stripe's events on Postgres (decision 0087), by Stripe's own id, so one delivered to two control planes at once is
//! kept once. A take leases one with a skipped row lock, as the webhooks' outbox does.

use std::time::Duration;

use weft_domain::Timestamp;
use weft_domain::billing::{STRIPE_EVENT_KEPT, StripeObject};
use weft_ports::{BillingStoreError, StripeEvent, StripeEventStore, TakenEvent};

use crate::billing::unavailable;
use crate::{PgStores, corrupt, millis};

type TakenRow = (String, String, String, String, Option<String>, Option<String>, i64, i32);

fn taken(
    (id, kind, about, object, subscription, customer, amount_paid, tries): TakenRow,
) -> Result<TakenEvent, BillingStoreError> {
    let bad = |e: &dyn std::fmt::Display| unavailable(corrupt("stripe_events", e));
    let about = StripeObject::parse(&about).ok_or_else(|| bad(&about))?;
    let event = StripeEvent { id, kind, about, object, subscription, customer, amount_paid };
    Ok(TakenEvent { event, tries: u32::try_from(tries).map_err(|e| bad(&e))? })
}

impl StripeEventStore for PgStores {
    async fn keep_event(&self, event: &StripeEvent, now: Timestamp) -> Result<bool, BillingStoreError> {
        let kept = sqlx::query(
            "INSERT INTO stripe_events (id, kind, about, object, subscription, customer, amount_paid, due) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8) ON CONFLICT (id) DO NOTHING",
        )
        .bind(&event.id)
        .bind(&event.kind)
        .bind(event.about.as_str())
        .bind(&event.object)
        .bind(&event.subscription)
        .bind(&event.customer)
        .bind(event.amount_paid)
        .bind(millis(now))
        .execute(&self.pool)
        .await
        .map_err(unavailable)?;
        Ok(kept.rows_affected() == 1)
    }

    /// The row's own lease is asked again with its lock, of the row as another control plane left it. Two events of one
    /// object may go out to two control planes that ask at the same moment, which costs a place and nothing else.
    async fn take_event(
        &self,
        now: Timestamp,
        lease: Duration,
    ) -> Result<Option<TakenEvent>, BillingStoreError> {
        let row: Option<TakenRow> = sqlx::query_as(
            "UPDATE stripe_events SET tries = tries + 1, lease_until = $2 WHERE id = (\
             SELECT id FROM stripe_events e WHERE handled_at IS NULL AND due <= $1 AND lease_until <= $1 \
             AND NOT EXISTS (SELECT 1 FROM stripe_events o WHERE o.handled_at IS NULL AND o.lease_until > $1 \
             AND o.about = e.about AND o.object = e.object) \
             ORDER BY due, id LIMIT 1 FOR UPDATE OF e SKIP LOCKED) \
             RETURNING id, kind, about, object, subscription, customer, amount_paid, tries",
        )
        .bind(millis(now))
        .bind(millis(now.plus(lease)))
        .fetch_optional(&self.pool)
        .await
        .map_err(unavailable)?;
        row.map(taken).transpose()
    }

    async fn settle_event(&self, id: &str, now: Timestamp) -> Result<(), BillingStoreError> {
        sqlx::query("UPDATE stripe_events SET handled_at = $2 WHERE id = $1 AND handled_at IS NULL")
            .bind(id)
            .bind(millis(now))
            .execute(&self.pool)
            .await
            .map_err(unavailable)?;
        sqlx::query("DELETE FROM stripe_events WHERE handled_at < $1")
            .bind(millis(now.minus(STRIPE_EVENT_KEPT)))
            .execute(&self.pool)
            .await
            .map_err(unavailable)?;
        Ok(())
    }

    async fn put_off_event(&self, taken: &TakenEvent, due: Timestamp) -> Result<(), BillingStoreError> {
        sqlx::query(
            "UPDATE stripe_events SET due = $3, lease_until = 0 \
             WHERE id = $1 AND tries = $2 AND handled_at IS NULL",
        )
        .bind(&taken.event.id)
        .bind(i32::try_from(taken.tries).unwrap_or(i32::MAX))
        .bind(millis(due))
        .execute(&self.pool)
        .await
        .map_err(unavailable)?;
        Ok(())
    }
}
