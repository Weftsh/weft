//! Server Hygiene & Patch Status (decision 0212): the agent route that keeps a report (`POST /v1/agent/hygiene`),
//! and what each server shows of the reports still fresh. You own your server's security; this is informational.

use std::collections::BTreeMap;

use axum::Json;
use axum::extract::rejection::JsonRejection;
use axum::extract::{Extension, State};
use weft_contracts::{ErrorCode, HygieneReport, HygieneView};
use weft_domain::{CveSummary, HYGIENE_FRESH_MS, ServerHygiene, ServerId, Timestamp, UnattendedStanding};
use weft_ports::{Clock, HygieneStore, HygieneStoreError};

use super::agent_caller::AgentCaller;
use super::failure::Failure;
use crate::state::{AppState, Stores};

impl From<HygieneStoreError> for Failure {
    fn from(error: HygieneStoreError) -> Self {
        Self::new(ErrorCode::Unavailable, error.to_string())
    }
}

/// Keeps an agent's hygiene report for its server. Unknown enum words become the safe unknown standing.
pub(super) async fn record<S: Stores>(
    State(state): State<AppState<S>>,
    Extension(agent): Extension<AgentCaller>,
    body: Result<Json<HygieneReport>, JsonRejection>,
) -> Result<Json<serde_json::Value>, Failure> {
    let Json(report) = body?;
    let server = agent.speaking_for(&state, &report.server).await?;
    let payload = report.hygiene;
    let unattended =
        UnattendedStanding::parse(&payload.unattended_upgrades).unwrap_or(UnattendedStanding::Unknown);
    let said = ServerHygiene {
        server,
        at: state.clock.now(),
        security_updates_pending: payload.security_updates_pending,
        updates_pending: payload.updates_pending,
        reboot_required: payload.reboot_required,
        unattended_upgrades: unattended,
        ssh_password_auth: payload.ssh_password_auth,
        ssh_guard: payload.ssh_guard.map(Into::into),
        firewall_active: payload.firewall_active,
        tls_cert_expires_in_days: payload.tls_cert_expires_in_days,
        disk: payload.disk.map(Into::into),
        agent_version: payload.agent_version,
        runtime_version: payload.runtime_version,
        target_version: None,
        version_drift: false,
        cve_summary: payload.cve_summary.map(|c| CveSummary {
            source: c.source,
            findings: c.findings,
            note: c.note,
        }),
    };
    let server = said.server.clone();
    if let Some(since) = state.hygiene.record(&agent.team, said).await? {
        crate::hooks::server_needs_attention(&state, &agent.team, &server, since).await;
    }
    Ok(Json(serde_json::json!({ "kept": true })))
}

/// Since when a server's hygiene report still holds at `now`.
pub(super) fn since(now: Timestamp) -> Timestamp {
    Timestamp::from_millis(now.as_millis().saturating_sub(HYGIENE_FRESH_MS))
}

/// A team's hygiene reports since `since`, by server, with the control plane's target release filled in. Those listing
/// its servers show none for one that was removed (`server_list::views`): what it last said is of a machine that is no
/// longer there.
pub(super) fn shown<S: Stores>(
    state: &AppState<S>,
    reports: Vec<ServerHygiene>,
) -> BTreeMap<ServerId, HygieneView> {
    let target = state.release_version.as_str();
    reports.into_iter().map(|said| (said.server.clone(), said.with_target(target).into())).collect()
}
