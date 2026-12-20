//! `clouds.size`, `clouds.sizes` and `clouds.sizes_for_token`: the size of the servers Weft makes in a cloud
//! account, picked from those the provider offers in its region. Left alone, an account keeps the size Weft picks.

use axum::extract::rejection::JsonRejection;
use axum::extract::{Path, State};
use axum::routing::{get, post, put};
use axum::{Json, Router};
use weft_contracts::{CloudView, ListSizes, SetSize, SizeView, SizesView};

use super::Team;
use super::clouds::{account_view, kind_and_provider};
use super::failure::Failure;
use crate::state::{AppState, Stores};

pub(super) fn routes<S: Stores>() -> Router<AppState<S>> {
    Router::new()
        .route("/v1/clouds/sizes", post(sizes_for_token::<S>))
        .route("/v1/clouds/{provider}/sizes", get(sizes::<S>))
        .route("/v1/clouds/{provider}/size", put(size::<S>))
}

fn sizes_view(offered: weft_application::SizesOffered) -> SizesView {
    SizesView {
        provider: offered.kind.as_str().to_owned(),
        region: offered.region,
        default: offered.default.to_owned(),
        current: offered.current,
        sizes: offered
            .sizes
            .into_iter()
            .map(|s| SizeView {
                default: s.slug == offered.default,
                size: s.slug,
                vcpus: s.vcpus,
                memory_mb: s.memory_mb,
                disk_gb: s.disk_gb,
                price_cents: s.price.as_ref().map(|p| p.cents),
                currency: s.price.map(|p| p.currency),
            })
            .collect(),
    }
}

/// Sets the size of the servers Weft makes in the account from now on.
pub(super) async fn size<S: Stores>(
    State(state): State<AppState<S>>,
    Team(team): Team,
    Path(provider): Path<String>,
    body: Result<Json<SetSize>, JsonRejection>,
) -> Result<Json<CloudView>, Failure> {
    let Json(input) = body?;
    let (kind, cloud) = kind_and_provider(&state, &provider)?;
    state.clouds(&team).set_size(cloud, kind, &input.size).await?;
    Ok(Json(account_view(&state, &team, kind).await?))
}

/// The sizes the connected account's provider offers in its region.
pub(super) async fn sizes<S: Stores>(
    State(state): State<AppState<S>>,
    Team(team): Team,
    Path(provider): Path<String>,
) -> Result<Json<SizesView>, Failure> {
    let (kind, cloud) = kind_and_provider(&state, &provider)?;
    Ok(Json(sizes_view(state.clouds(&team).sizes_of_account(cloud, kind).await?)))
}

/// The sizes a provider offers in a region, with a token used for this call alone and never kept.
pub(super) async fn sizes_for_token<S: Stores>(
    State(state): State<AppState<S>>,
    Team(team): Team,
    body: Result<Json<ListSizes>, JsonRejection>,
) -> Result<Json<SizesView>, Failure> {
    let Json(input) = body?;
    let (kind, cloud) = kind_and_provider(&state, &input.provider)?;
    let offered = state.clouds(&team).sizes_for_token(cloud, kind, &input.region, &input.token).await?;
    Ok(Json(sizes_view(offered)))
}
