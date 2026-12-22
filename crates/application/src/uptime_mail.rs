//! When a production uptime change is mailed (decision 0197): delay, deploy pause, baseline, mute, and
//! recovery only after a mailed down.

use weft_domain::{
    ACME_TLS_GRACE, Activity, DEPLOY_ALERT_GRACE, EnvTarget, Project, ResolvedAlertPrefs, RevisionStatus,
    Timestamp, UptimeChange, downtime_alert_due, flap_allows, is_tls_issuance_failure, uptime_incident_key,
};
use weft_ports::{AlertStore, DeploymentStore, EndOf, Mail};

use super::UptimeError;

/// What the mail of a change is judged by.
pub(crate) struct MailCtx<'a, A, D> {
    pub activity: &'a A,
    pub deployments: &'a D,
    pub project: &'a Project,
    pub prefs: &'a ResolvedAlertPrefs,
    pub now: Timestamp,
}

/// How the words of a production-down alert begin, for its end to take back one that is still waiting.
pub(crate) fn down_alert_prefix(project: &Project) -> String {
    format!("{}'s production is down [{}]", project.name, project.id)
}

/// The mail of `change`, whose entry in the activity log is `entry`: none, or from when.
pub(crate) async fn of<A: AlertStore, D: DeploymentStore>(
    ctx: &MailCtx<'_, A, D>,
    entry: &Activity,
    change: &UptimeChange,
    ever_healthy: bool,
) -> Result<Mail, UptimeError> {
    match change {
        UptimeChange::Down { reason, since, .. } => mail_down(ctx, entry, reason, *since, ever_healthy).await,
        UptimeChange::Up { at, down_for, .. } => Ok(mail_up(ctx, entry, at.minus(*down_for))),
    }
}

/// Without a check production ever answered, down is logged and not mailed.
async fn mail_down<A: AlertStore, D: DeploymentStore>(
    ctx: &MailCtx<'_, A, D>,
    entry: &Activity,
    reason: &str,
    since: Timestamp,
    ever_healthy: bool,
) -> Result<Mail, UptimeError> {
    if !ctx.prefs.uptime_alerts_enabled || !ever_healthy {
        return Ok(Mail::None);
    }
    let key = uptime_incident_key(&ctx.project.id);
    let last = ctx.activity.last_incident(&ctx.project.team, &key).await?;
    if !flap_allows(last, ctx.now) {
        return Ok(Mail::None);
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
    Ok(Mail::From { alert: entry.clone(), due })
}

/// The alert of the outage that began at `since` taken back while it waits, whatever the team's preferences; else the
/// recovery, where they allow it, if that alert was mailed.
fn mail_up<A, D>(ctx: &MailCtx<'_, A, D>, entry: &Activity, since: Timestamp) -> Mail {
    let wanted = ctx.prefs.uptime_alerts_enabled && ctx.prefs.uptime_recovery_alerts;
    Mail::End(EndOf {
        begins: down_alert_prefix(ctx.project),
        incident: uptime_incident_key(&ctx.project.id),
        since,
        alert: wanted.then(|| entry.clone()),
        due: ctx.now,
    })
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
