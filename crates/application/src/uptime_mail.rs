//! When a production uptime change is mailed (decision 0197): delay, deploy pause, baseline, mute, and
//! recovery only after a mailed down — activity is always written by the caller first.

use std::time::Duration;

use weft_domain::{
    ACME_TLS_GRACE, Activity, DEPLOY_ALERT_GRACE, EnvTarget, Project, ResolvedAlertPrefs, RevisionStatus,
    Timestamp, UptimeChange, downtime_alert_due, flap_allows, is_tls_issuance_failure, uptime_incident_key,
};
use weft_ports::{AlertStore, DeploymentStore};

use super::UptimeError;

/// Shared inputs for enqueueing uptime mail after an activity entry is written.
struct MailCtx<'a, A, D> {
    activity: &'a A,
    deployments: &'a D,
    project: &'a Project,
    prefs: &'a ResolvedAlertPrefs,
    now: Timestamp,
}

/// Prefix used to find and withdraw an unsent production-down outbox row.
pub(crate) fn down_alert_prefix(project: &Project) -> String {
    format!("{}'s production is down [{}]", project.name, project.id)
}

/// After the activity entry for `change` is written: enqueue, defer, or skip mail.
#[allow(clippy::too_many_arguments)] // mirrors `Uptime::tell`'s stores + the change payload
pub(crate) async fn after_change<A, D>(
    activity: &A,
    deployments: &D,
    project: &Project,
    prefs: &ResolvedAlertPrefs,
    entry: Activity,
    change: &UptimeChange,
    ever_healthy: bool,
    now: Timestamp,
) -> Result<(), UptimeError>
where
    A: AlertStore,
    D: DeploymentStore,
{
    let ctx = MailCtx { activity, deployments, project, prefs, now };
    match change {
        UptimeChange::Down { reason, since, .. } => {
            mail_down(&ctx, entry, reason, *since, ever_healthy).await
        }
        UptimeChange::Up { at, down_for, .. } => mail_up(&ctx, entry, *at, *down_for).await,
    }
}

async fn mail_down<A, D>(
    ctx: &MailCtx<'_, A, D>,
    entry: Activity,
    reason: &str,
    since: Timestamp,
    ever_healthy: bool,
) -> Result<(), UptimeError>
where
    A: AlertStore,
    D: DeploymentStore,
{
    if !ctx.prefs.uptime_alerts_enabled || !ever_healthy {
        return Ok(());
    }
    let key = uptime_incident_key(&ctx.project.id);
    let last = ctx.activity.last_incident(&ctx.project.team, &key).await?;
    if !flap_allows(last, ctx.now) {
        return Ok(());
    }
    let mut due = downtime_alert_due(since, ctx.prefs.downtime_alert_delay);
    if ctx.prefs.pause_alerts_during_deploy
        && let Some(deploy_due) = deploy_mail_due(ctx.deployments, ctx.project, since, ctx.now).await?
        && deploy_due > due
    {
        due = deploy_due;
    }
    if is_tls_issuance_failure(reason) && first_production(ctx.deployments, ctx.project).await? {
        let acme_due = since.plus(ACME_TLS_GRACE);
        if acme_due > due {
            due = acme_due;
        }
    }
    ctx.activity.enqueue_alert(entry, due).await?;
    Ok(())
}

async fn mail_up<A, D>(
    ctx: &MailCtx<'_, A, D>,
    entry: Activity,
    at: Timestamp,
    down_for: Duration,
) -> Result<(), UptimeError>
where
    A: AlertStore,
    D: DeploymentStore,
{
    let prefix = down_alert_prefix(ctx.project);
    let withdrawn = ctx.activity.withdraw_unsent(&ctx.project.team, &prefix).await?;
    if withdrawn > 0 {
        return Ok(());
    }
    if !ctx.prefs.uptime_alerts_enabled || !ctx.prefs.uptime_recovery_alerts {
        return Ok(());
    }
    let key = uptime_incident_key(&ctx.project.id);
    let Some(mailed) = ctx.activity.last_incident(&ctx.project.team, &key).await? else {
        return Ok(());
    };
    let outage_since = at.minus(down_for);
    if mailed < outage_since {
        return Ok(());
    }
    ctx.activity.enqueue_alert(entry, ctx.now).await?;
    Ok(())
}

async fn first_production<D: DeploymentStore>(
    deployments: &D,
    project: &Project,
) -> Result<bool, UptimeError> {
    let alias = deployments.alias(&project.id).await?;
    Ok(alias.previous().is_empty() && alias.current().is_some())
}

/// When deploy-pause applies: due time at the end of the grace, or `None` when nothing is in flight.
async fn deploy_mail_due<D: DeploymentStore>(
    deployments: &D,
    project: &Project,
    failing_since: Timestamp,
    now: Timestamp,
) -> Result<Option<Timestamp>, UptimeError> {
    let revisions = deployments.revisions(&project.id).await?;
    let building = revisions.iter().any(|revision| {
        revision.environment == EnvTarget::Production && revision.status == RevisionStatus::Building
    });
    if building {
        return Ok(Some(now.plus(DEPLOY_ALERT_GRACE)));
    }
    let alias = deployments.alias(&project.id).await?;
    let Some(current) = alias.current() else {
        return Ok(None);
    };
    let Some(revision) = revisions.iter().find(|revision| revision.id == *current) else {
        return Ok(None);
    };
    if revision.status != RevisionStatus::Ready {
        return Ok(None);
    }
    let ready_for = now.since(revision.created_at);
    if ready_for < DEPLOY_ALERT_GRACE {
        return Ok(Some(
            revision.created_at.plus(DEPLOY_ALERT_GRACE).max(failing_since.plus(DEPLOY_ALERT_GRACE)),
        ));
    }
    Ok(None)
}
