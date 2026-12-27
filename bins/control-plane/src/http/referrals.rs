//! `referrals.show` and `referrals.copied` (decision 0198).

use std::collections::BTreeMap;

use axum::Json;
use axum::extract::State;
use axum::routing::{get, post};
use axum::{Extension, Router};
use weft_application::ReferralError;
use weft_contracts::{ErrorCode, ReferralView};
use weft_domain::{Caller, Outside, Property};

use super::Team;
use super::failure::Failure;
use crate::state::{AppState, Stores};

impl From<ReferralError> for Failure {
    fn from(error: ReferralError) -> Self {
        Self::new(ErrorCode::Unavailable, error.to_string())
    }
}

fn member_login(caller: &Caller) -> Result<weft_domain::GitHubLogin, Failure> {
    match caller {
        Caller::Member(login) => Ok(login.clone()),
        _ => Err(Failure::new(ErrorCode::Forbidden, "only a signed-in member has a personal referral link")),
    }
}

fn view(shown: weft_application::ReferralShown) -> ReferralView {
    ReferralView {
        code: shown.code,
        link: shown.link,
        signed_up: shown.stats.signed_up,
        converted: shown.stats.converted,
        free_months: shown.stats.free_months,
        earned_cents: shown.stats.earned_cents,
    }
}

pub(super) fn routes<S: Stores>() -> Router<AppState<S>> {
    Router::new().route("/v1/referrals", get(show::<S>)).route("/v1/referrals/copied", post(copied::<S>))
}

pub(super) async fn show<S: Stores>(
    State(state): State<AppState<S>>,
    Extension(caller): Extension<Caller>,
) -> Result<Json<ReferralView>, Failure> {
    let login = member_login(&caller)?;
    Ok(Json(view(state.referrals().show(&login).await?)))
}

/// `POST /v1/referrals/copied`: the dashboard tells us the person copied their link (PostHog).
pub(super) async fn copied<S: Stores>(
    State(state): State<AppState<S>>,
    Extension(caller): Extension<Caller>,
    Team(team): Team,
) -> Result<Json<ReferralView>, Failure> {
    let login = member_login(&caller)?;
    let shown = state.referrals().show(&login).await?;
    state.capture(
        &team,
        "referral_link_copied",
        BTreeMap::from([
            ("code".to_owned(), Property::outside(Outside::ReferralCode, &shown.code)),
            ("by".to_owned(), "member".into()),
            ("product".to_owned(), "weft".into()),
            ("source".to_owned(), "weft-frontend".into()),
            ("surface".to_owned(), "dashboard".into()),
        ]),
    );
    Ok(Json(view(shown)))
}
