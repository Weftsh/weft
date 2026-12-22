//! Referral codes and attributions on Postgres (decision 0198).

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
        "id, referrer_login, referred_team, referred_login, code, standing, amount_cents, stripe_balance_tx, \
         created_at, credited_at"
    };
}

type CodeRow = (String, String, i64);
type ReferralRow = (String, String, String, String, String, String, i64, Option<String>, i64, Option<i64>);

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
            ") VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10) ON CONFLICT (referred_team) DO NOTHING"
        ))
        .bind(&made.id)
        .bind(made.referrer.as_str())
        .bind(made.referred_team.as_str())
        .bind(made.referred_login.as_str())
        .bind(&made.code)
        .bind(made.standing.as_str())
        .bind(i64::try_from(made.amount_cents).unwrap_or(i64::MAX))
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

    async fn settle_award(
        &self,
        id: &str,
        cents: u64,
        at: Timestamp,
    ) -> Result<Option<Referral>, ReferralStoreError> {
        sqlx::query(
            "UPDATE referrals SET amount_cents = $2, award_set_at = $3 \
             WHERE id = $1 AND standing = 'pending' AND award_set_at IS NULL",
        )
        .bind(id)
        .bind(i64::try_from(cents).unwrap_or(i64::MAX))
        .bind(millis(at))
        .execute(&self.pool)
        .await
        .map_err(unavailable)?;
        self.referral_by_id(id).await
    }

    async fn credit_to(
        &self,
        id: &str,
        customer: &str,
        gone: Option<&str>,
    ) -> Result<Option<String>, ReferralStoreError> {
        sqlx::query_scalar(
            "UPDATE referrals SET award_customer = \
             CASE WHEN award_customer IS NULL OR award_customer = $3 THEN $2 ELSE award_customer END \
             WHERE id = $1 AND standing = 'pending' RETURNING award_customer",
        )
        .bind(id)
        .bind(customer)
        .bind(gone)
        .fetch_optional(&self.pool)
        .await
        .map_err(unavailable)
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
