//! Reports of abuse and takedowns (decision 0089): the operator's `abuse.list`, `abuse.takedown`, `abuse.restore`
//! and `abuse.dismiss`. Only the operator's token reaches them: the scope check in front of every route refuses any
//! other (`Guard::Operator`), and each handler asks again. A takedown reaches DNS and every routing table with their
//! next pass: both leave out what is taken down whenever they are worked out.

use axum::extract::rejection::JsonRejection;
use axum::extract::{Extension, Path, State};
use axum::routing::{get, post};
use axum::{Json, Router};
use weft_application::{AbuseError, AbuseOverview, takedown_refusal};
use weft_contracts::{AbuseView, ErrorCode, ReportDismissed, ReportView, Restored, TakeDown, TakedownView};
use weft_domain::{Caller, Project};

use super::failure::Failure;
use crate::scopes::ONLY_THE_OPERATOR;
use crate::state::{AppState, Stores};

/// The four operations' routes, merged into the API's under its token and idempotency checks.
pub(super) fn routes<S: Stores>() -> Router<AppState<S>> {
    Router::new()
        .route("/v1/abuse", get(list::<S>))
        .route("/v1/abuse/takedowns/{project}", post(take_down::<S>).delete(restore::<S>))
        .route("/v1/abuse/reports/{report}/dismiss", post(dismiss::<S>))
}

async fn list<S: Stores>(
    State(state): State<AppState<S>>,
    Extension(caller): Extension<Caller>,
) -> Result<Json<AbuseView>, Failure> {
    operator(&caller)?;
    Ok(Json(view(&state.abuse_reports().overview().await?)))
}

async fn take_down<S: Stores>(
    State(state): State<AppState<S>>,
    Extension(caller): Extension<Caller>,
    Path(project): Path<String>,
    body: Result<Json<TakeDown>, JsonRejection>,
) -> Result<Json<TakedownView>, Failure> {
    operator(&caller)?;
    let Json(TakeDown { reason }) = body?;
    let taken = state.abuse_reports().take_down(&project, &reason).await?;
    state.changes.announce(Some(&taken.team)).await;
    Ok(Json(TakedownView::of(&taken.takedown, taken.project.as_str(), taken.team.as_str())))
}

async fn restore<S: Stores>(
    State(state): State<AppState<S>>,
    Extension(caller): Extension<Caller>,
    Path(project): Path<String>,
) -> Result<Json<Restored>, Failure> {
    operator(&caller)?;
    let project = state.abuse_reports().restore(&project).await?;
    state.changes.announce(Some(&project.team)).await;
    Ok(Json(Restored { project: project.name.to_string() }))
}

async fn dismiss<S: Stores>(
    State(state): State<AppState<S>>,
    Extension(caller): Extension<Caller>,
    Path(report): Path<String>,
) -> Result<Json<ReportDismissed>, Failure> {
    operator(&caller)?;
    state.abuse_reports().dismiss(&report).await?;
    Ok(Json(ReportDismissed { id: report }))
}

/// Refuses a deploy of a project taken down, saying why and by whom (decision 0089).
pub(super) async fn refuse_taken_down<S: Stores>(
    state: &AppState<S>,
    project: &Project,
) -> Result<(), Failure> {
    match takedown_refusal(&*state.reports, project).await? {
        Some(why) => Err(Failure::new(ErrorCode::Forbidden, why)),
        None => Ok(()),
    }
}

fn operator(caller: &Caller) -> Result<(), Failure> {
    match caller {
        Caller::Operator => Ok(()),
        _ => Err(Failure::new(ErrorCode::Forbidden, ONLY_THE_OPERATOR)),
    }
}

fn view(overview: &AbuseOverview) -> AbuseView {
    let reports = overview.reports.iter().map(|r| ReportView::of(&r.report, r.project.as_str())).collect();
    let taken_down = overview
        .taken_down
        .iter()
        .map(|t| TakedownView::of(&t.takedown, t.project.as_str(), t.team.as_str()))
        .collect();
    AbuseView { reports, taken_down }
}

impl From<AbuseError> for Failure {
    fn from(error: AbuseError) -> Self {
        let code = match &error {
            AbuseError::Report(_) | AbuseError::Takedown(_) => ErrorCode::InvalidInput,
            AbuseError::NoProject(_) | AbuseError::NoReport(_) => ErrorCode::NotFound,
            AbuseError::NotDown(_) | AbuseError::Ambiguous { .. } => ErrorCode::Conflict,
            AbuseError::Reputation(_) | AbuseError::Unavailable(_) => ErrorCode::Unavailable,
        };
        Self::new(code, error.to_string())
    }
}
