//! Referral codes and attributions on Postgres (decision 0198).

use std::time::Duration;

use weft_domain::{GitHubLogin, Referral, ReferralCode, ReferralStanding, TeamId, Timestamp};
use weft_ports::{ReferralStore, ReferralStoreError};

use crate::{PgStores, corrupt, millis, readable, timestamp};

macro_rules! code_columns {
    () => {
        "login, code, created_at"
    };
}

macro_rules! referral_columns {
    () => {
        "id, referrer_login, referred_team, referred_login, code, standing, amount_cents, award_customer, \
         award_moved_to, stripe_balance_tx, created_at, credited_at"
    };
}

type CodeRow = (String, String, i64);
type ReferralRow = (
    String,
    String,
    String,
    String,
    String,
    String,
    i64,
    Option<String>,
    Option<String>,
    Option<String>,
    i64,
    Option<i64>,
);

fn unavailable(error: impl std::fmt::Display) -> ReferralStoreError {
    ReferralStoreError::Unavailable(error.to_string())
}

fn code((login, code, created_at): CodeRow) -> Result<ReferralCode, ReferralStoreError> {
    let bad = |e: &dyn std::fmt::Display| unavailable(corrupt("referral_codes", e));
    Ok(ReferralCode {
        login: GitHubLogin::parse(&login).map_err(|e| bad(&e))?,
        code,
        created_at: timestamp(created_at),
    })
}

fn referral(
    (
        id,
        referrer_login,
        referred_team,
        referred_login,
        code,
        standing,
        amount_cents,
        award_customer,
        award_moved_to,
        stripe_balance_tx,
        created_at,
        credited_at,
    ): ReferralRow,
) -> Result<Referral, ReferralStoreError> {
    let bad = |e: &dyn std::fmt::Display| unavailable(corrupt("referrals", e));
    Ok(Referral {
        id,
        referrer: GitHubLogin::parse(&referrer_login).map_err(|e| bad(&e))?,
        referred_team: TeamId::parse(&referred_team).map_err(|e| bad(&e))?,
        referred_login: GitHubLogin::parse(&referred_login).map_err(|e| bad(&e))?,
        code,
        standing: ReferralStanding::parse(&standing).ok_or_else(|| bad(&standing))?,
        amount_cents: u64::try_from(amount_cents).map_err(|e| bad(&e))?,
        award_customer,
        award_moved_to,
        stripe_balance_tx,
        created_at: timestamp(created_at),
        credited_at: credited_at.map(timestamp),
    })
}

impl PgStores {
    async fn referral_by_id(&self, id: &str) -> Result<Option<Referral>, ReferralStoreError> {
        let row: Option<ReferralRow> =
            sqlx::query_as(concat!("SELECT ", referral_columns!(), " FROM referrals WHERE id = $1"))
                .bind(id)
                .fetch_optional(&self.pool)
                .await
                .map_err(unavailable)?;
        row.map(referral).transpose()
    }
}

impl ReferralStore for PgStores {
    async fn code_for(&self, login: &GitHubLogin) -> Result<Option<ReferralCode>, ReferralStoreError> {
        let row: Option<CodeRow> =
            sqlx::query_as(concat!("SELECT ", code_columns!(), " FROM referral_codes WHERE login = $1"))
                .bind(login.as_str())
                .fetch_optional(&self.pool)
                .await
                .map_err(unavailable)?;
        row.map(code).transpose()
    }

    async fn ensure_code(&self, made: &ReferralCode) -> Result<ReferralCode, ReferralStoreError> {
        sqlx::query(
            "INSERT INTO referral_codes (login, code, created_at) VALUES ($1, $2, $3) \
             ON CONFLICT (login) DO NOTHING",
        )
        .bind(made.login.as_str())
        .bind(&made.code)
        .bind(millis(made.created_at))
        .execute(&self.pool)
        .await
        .map_err(unavailable)?;
        self.code_for(&made.login).await?.ok_or_else(|| {
            unavailable(corrupt("referral_codes", format!("{} missing after ensure", made.login)))
        })
    }

    async fn by_code(&self, code_value: &str) -> Result<Option<ReferralCode>, ReferralStoreError> {
        let row: Option<CodeRow> =
            sqlx::query_as(concat!("SELECT ", code_columns!(), " FROM referral_codes WHERE code = $1"))
                .bind(code_value)
                .fetch_optional(&self.pool)
                .await
                .map_err(unavailable)?;
        row.map(code).transpose()
    }

    async fn attribute(&self, made: Referral) -> Result<Referral, ReferralStoreError> {
        sqlx::query(concat!(
            "INSERT INTO referrals (",
            referral_columns!(),
            ") VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12) ON CONFLICT (referred_team) DO NOTHING"
        ))
        .bind(&made.id)
        .bind(made.referrer.as_str())
        .bind(made.referred_team.as_str())
        .bind(made.referred_login.as_str())
        .bind(&made.code)
        .bind(made.standing.as_str())
        .bind(i64::try_from(made.amount_cents).unwrap_or(i64::MAX))
        .bind(&made.award_customer)
        .bind(&made.award_moved_to)
        .bind(&made.stripe_balance_tx)
        .bind(millis(made.created_at))
        .bind(made.credited_at.map(millis))
        .execute(&self.pool)
        .await
        .map_err(unavailable)?;
        self.referral_for_team(&made.referred_team).await?.ok_or_else(|| {
            unavailable(corrupt("referrals", format!("{} missing after attribute", made.referred_team)))
        })
    }

    async fn referral_for_team(&self, team: &TeamId) -> Result<Option<Referral>, ReferralStoreError> {
        let row: Option<ReferralRow> = sqlx::query_as(concat!(
            "SELECT ",
            referral_columns!(),
            " FROM referrals WHERE referred_team = $1"
        ))
        .bind(team.as_str())
        .fetch_optional(&self.pool)
        .await
        .map_err(unavailable)?;
        row.map(referral).transpose()
    }

    async fn referrals_of(&self, referrer: &GitHubLogin) -> Result<Vec<Referral>, ReferralStoreError> {
        let rows: Vec<ReferralRow> = sqlx::query_as(concat!(
            "SELECT ",
            referral_columns!(),
            " FROM referrals WHERE referrer_login = $1 ORDER BY created_at DESC, id DESC"
        ))
        .bind(referrer.as_str())
        .fetch_all(&self.pool)
        .await
        .map_err(unavailable)?;
        Ok(readable(rows, referral))
    }

    /// Whether a row is due is asked again with its lock, of the row as another control plane left it. One that is locked,
    /// as another takes it or its credit is written, is passed over.
    async fn take_waiting(
        &self,
        now: Timestamp,
        again_after: Duration,
        limit: usize,
    ) -> Result<Vec<Referral>, ReferralStoreError> {
        let rows: Vec<ReferralRow> = sqlx::query_as(concat!(
            "WITH due AS MATERIALIZED (\
             SELECT id AS due_id, taken_at AS before FROM referrals \
             WHERE standing = 'pending' AND (taken_at IS NULL OR taken_at + $2 <= $1) \
             ORDER BY taken_at NULLS FIRST, created_at, id COLLATE \"C\" LIMIT $3 FOR UPDATE SKIP LOCKED), \
             taken AS (UPDATE referrals SET taken_at = $1 FROM due WHERE id = due_id RETURNING referrals.*, before) \
             SELECT ",
            referral_columns!(),
            " FROM taken ORDER BY before NULLS FIRST, created_at, id COLLATE \"C\""
        ))
        .bind(millis(now))
        .bind(i64::try_from(again_after.as_millis()).unwrap_or(i64::MAX))
        .bind(i64::try_from(limit).unwrap_or(i64::MAX))
        .fetch_all(&self.pool)
        .await
        .map_err(unavailable)?;
        Ok(readable(rows, referral))
    }

    async fn settle_award(
        &self,
        id: &str,
        customer: &str,
        cents: u64,
        at: Timestamp,
    ) -> Result<Option<Referral>, ReferralStoreError> {
        sqlx::query(
            "UPDATE referrals SET amount_cents = $2, award_set_at = $3, award_customer = $4 \
             WHERE id = $1 AND standing = 'pending' AND award_set_at IS NULL",
        )
        .bind(id)
        .bind(i64::try_from(cents).unwrap_or(i64::MAX))
        .bind(millis(at))
        .bind(customer)
        .execute(&self.pool)
        .await
        .map_err(unavailable)?;
        self.referral_by_id(id).await
    }

    async fn move_award(
        &self,
        id: &str,
        from: &str,
        to: &str,
    ) -> Result<Option<Referral>, ReferralStoreError> {
        sqlx::query(
            "UPDATE referrals SET award_moved_to = $3 \
             WHERE id = $1 AND standing = 'pending' AND COALESCE(award_moved_to, award_customer) = $2",
        )
        .bind(id)
        .bind(from)
        .bind(to)
        .execute(&self.pool)
        .await
        .map_err(unavailable)?;
        self.referral_by_id(id).await
    }

    async fn mark_credited(
        &self,
        id: &str,
        stripe_balance_tx: &str,
        at: Timestamp,
    ) -> Result<Option<Referral>, ReferralStoreError> {
        let updated = sqlx::query(
            "UPDATE referrals SET standing = 'credited', stripe_balance_tx = $2, credited_at = $3 \
             WHERE id = $1 AND standing = 'pending'",
        )
        .bind(id)
        .bind(stripe_balance_tx)
        .bind(millis(at))
        .execute(&self.pool)
        .await
        .map_err(unavailable)?
        .rows_affected();
        if updated == 0 {
            return Ok(None);
        }
        self.referral_by_id(id).await
    }
}

#[cfg(test)]
mod tests {
    use weft_testkit::referral_store::signed_up;

    use super::*;
    use crate::tests::{fresh, run};

    /// The model's `Move` (`specs/tla/ReferralReward.tla`): two tries that write a customer each would credit both.
    #[test]
    fn two_that_move_a_credit_at_once_agree_on_one_customer() {
        run(async {
            let (stores, ()) = fresh().await;
            for n in 0..20 {
                let id = format!("rfr_{n}");
                signed_up(&stores, &id, &format!("hubot-{n}"), 2).await;
                stores.settle_award(&id, "cus_a", 100, timestamp(3)).await.unwrap();
                let (one, other) = tokio::join!(
                    stores.move_award(&id, "cus_a", "cus_b"),
                    stores.move_award(&id, "cus_a", "cus_c")
                );
                let (one, other) = (one.unwrap().unwrap(), other.unwrap().unwrap());
                assert!(one.award_moved_to.is_some());
                assert_eq!(one, other);
            }
        });
    }
}
