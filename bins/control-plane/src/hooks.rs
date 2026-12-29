//! Outbound Standard Webhooks as the control plane runs them (decision 0209): the poster and signer behind the
//! use case, the loop that sends due deliveries every half minute, and the places a lifecycle event is queued.
//!
//! `deploy.started` is queued as the first server is handed a deploy's build, made ahead or not (`http::agent::claim_one`).
//! `deploy.succeeded` and `deploy.failed` are queued by `deploy_ended`, wherever a deploy ends: its build reported or past
//! its time limit (`http::agent`), its variables not opening or its prebuild failed as it is claimed, and its server quiet
//! on every attempt, as whoever looks next finds (a claim, a run being read, this loop). `server.offline` is queued by
//! `servers_offline`, from what the store holds, after each look at the servers and each failover that told a team, and
//! `server.hygiene_alert` as a server's report is kept (`http::hygiene`). A rebuild and a run queue nothing. An event is queued once for each endpoint however often it is told (decision 0236).

use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;

use weft_adapter_crypto::StandardWebhooks;
use weft_adapter_fetch::HttpWebhooks;
use weft_adapter_postgres::on_one_connection;
use weft_application::{DeliveryPass, Ended, Happened, Webhooks, WebhooksError};
use weft_domain::{
    HYGIENE_FRESH_MS, JobId, Project, Revision, RevisionStatus, ServerId, TeamId, Timestamp, WebhookDelivery,
    WebhookEventType,
};
use weft_ports::{
    Clock, Ids, JobQueue, ProjectStore, Sealer, ServerStore, WebhookPostError, WebhookPoster, WebhookSigner,
};

use crate::side_by_side::side_by_side;
use crate::state::{AppState, Stores};

/// How often the outbox is looked at: a delivery is attempted within half a minute of being due.
pub const EVERY: Duration = Duration::from_secs(30);

/// How many passes one look makes at most, while each is full: what is due goes out at once, and a look still ends.
const MOST_PASSES: usize = 10;

/// How long after a server's last call a look that did not tell its team still queues `server.offline`: the one that did
/// tell them may have stopped, or its store failed, before it queued any.
const OUTAGE_IS_NEWS: Duration = Duration::from_secs(60 * 60);

/// The poster, behind one object-safe trait. [`WebhookPoster`] is not object-safe.
pub trait PostWebhook: Send + Sync {
    fn post_webhook<'a>(
        &'a self,
        url: &'a str,
        headers: &'a [(&'a str, &'a str)],
        body: &'a [u8],
    ) -> Pin<Box<dyn Future<Output = Result<u16, WebhookPostError>> + Send + 'a>>;
}

impl<T: WebhookPoster + ?Sized> PostWebhook for T {
    fn post_webhook<'a>(
        &'a self,
        url: &'a str,
        headers: &'a [(&'a str, &'a str)],
        body: &'a [u8],
    ) -> Pin<Box<dyn Future<Output = Result<u16, WebhookPostError>> + Send + 'a>> {
        Box::pin(WebhookPoster::post(self, url, headers, body))
    }
}

impl WebhookPoster for dyn PostWebhook + '_ {
    async fn post(&self, url: &str, headers: &[(&str, &str)], body: &[u8]) -> Result<u16, WebhookPostError> {
        self.post_webhook(url, headers, body).await
    }
}

/// The webhook use case over this control plane's store, poster and signer.
pub type HooksOf<'a, S> =
    Webhooks<'a, <S as Stores>::Webhooks, dyn PostWebhook, dyn WebhookSigner, dyn Sealer, dyn Ids, dyn Clock>;

impl<S: Stores> AppState<S> {
    pub fn hooks(&self) -> HooksOf<'_, S> {
        Webhooks {
            store: &*self.webhooks,
            poster: &*self.webhook_sending.poster,
            signer: &*self.webhook_sending.signer,
            seal: &*self.sealer,
            ids: &*self.ids,
            clock: &*self.clock,
        }
    }
}

/// What a delivery is sent with.
#[derive(Clone)]
pub(crate) struct Sending {
    /// POSTs signed deliveries to public addresses only.
    pub(crate) poster: Arc<dyn PostWebhook>,
    /// Signs them (`whsec_` secrets).
    signer: Arc<dyn WebhookSigner>,
}

impl Sending {
    pub(crate) fn new() -> Self {
        Self { poster: poster(), signer: Arc::new(StandardWebhooks) }
    }
}

/// A poster that connects only to public addresses, or one that fails every delivery when it cannot start.
fn poster() -> Arc<dyn PostWebhook> {
    match HttpWebhooks::new() {
        Ok(poster) => Arc::new(poster),
        Err(error) => {
            tracing::error!(%error, "the poster of webhooks did not start");
            Arc::new(PosterDown)
        }
    }
}

#[derive(Debug)]
struct PosterDown;

impl PostWebhook for PosterDown {
    fn post_webhook<'a>(
        &'a self,
        _url: &'a str,
        _headers: &'a [(&'a str, &'a str)],
        _body: &'a [u8],
    ) -> Pin<Box<dyn Future<Output = Result<u16, WebhookPostError>> + Send + 'a>> {
        Box::pin(async { Err(WebhookPostError::Failed("the webhook poster did not start".into())) })
    }
}

/// Sends what is due, a pass after another while each is full. All a pass asks the database it asks in the places the
/// loops share, and it holds none while an endpoint is asked (decision 1288).
pub async fn send<S: Stores>(state: &AppState<S>) -> Result<DeliveryPass, WebhooksError> {
    let mut sent = DeliveryPass::default();
    for _ in 0..MOST_PASSES {
        let claimed = state.database.loop_places.ask(state.hooks().claim()).await?;
        // How many a pass claims is the most that go at once.
        let sending = side_by_side(&[], claimed.into_iter().map(|one| deliver(state.clone(), one))).await;
        // One that panicked is claimed again once its lease is up.
        let pass = sending
            .into_iter()
            .map(|one| one.unwrap_or(DeliveryPass::LET_GO))
            .fold(DeliveryPass::default(), |pass, one| pass.and(&one));
        sent = sent.and(&pass);
        if !pass.is_full() {
            break;
        }
    }
    Ok(sent)
}

/// Sends one claimed `delivery`, and keeps how that ended as soon as it is known, whatever becomes of the others. An end
/// goes before the reads of those not sent yet: one that is not kept in time is sent again.
pub(crate) async fn deliver<S: Stores>(state: AppState<S>, delivery: WebhookDelivery) -> DeliveryPass {
    let (hooks, places) = (state.hooks(), &state.database.loop_places);
    let place = places.place_to_begin().await;
    let read = on_one_connection(hooks.read(&delivery)).await;
    drop(place);
    let end = match read {
        Ok(endpoint) => hooks.post(&delivery, &endpoint).await,
        Err(end) => Some(end),
    };
    match end {
        Some(end) => places.ask(hooks.keep(&delivery, end)).await,
        None => DeliveryPass::LET_GO,
    }
}

/// Fails the deploys whose server went quiet on every attempt, carries on those left half ended, and tells their teams'
/// webhooks: with one server in the pool, and that one quiet, no claim comes to find them.
pub(crate) async fn fail_quiet_deploys<S: Stores>(state: &AppState<S>) {
    match state.builds().expire().await {
        Ok(ended) => found_ended(state, ended).await,
        Err(error) => tracing::error!(%error, "deploys on quiet servers were not looked for"),
    }
}

/// Sends due deliveries every `EVERY` until the process stops.
pub async fn run<S: Stores>(state: AppState<S>) {
    loop {
        tokio::time::sleep(EVERY).await;
        fail_quiet_deploys(&state).await;
        match send(&state).await {
            Ok(pass) => say(&pass),
            Err(error) => tracing::error!(%error, "the webhooks due were not sent"),
        }
    }
}

/// Says what a pass did, louder when a webhook was not delivered.
fn say(pass: &DeliveryPass) {
    let went = pass.retrying == 0 && pass.gave_up == 0;
    match said(pass) {
        Some(did) if went => tracing::info!(%did, "went through the webhooks due"),
        Some(did) => tracing::warn!(%did, "a webhook due was not delivered"),
        None => {}
    }
}

/// Queues `event`, which happened to `about`, for the team's endpoints that subscribe to it, and answers whether it is
/// queued for all of them. A failure is logged and does not fail the caller.
async fn note<S: Stores>(
    state: &AppState<S>,
    team: &TeamId,
    event: WebhookEventType,
    about: &str,
    data_json: &str,
) -> bool {
    let queued = state.hooks().emit(team, event, about, data_json).await;
    if let Err(error) = &queued {
        tracing::error!(%event, %error, "a webhook's event was not queued");
    }
    queued.is_ok()
}

/// `server.offline` for each server the store holds as offline that `told` names, its team told just now, or that went
/// offline in the last hour. Read from the store rather than passed on, since a failover tells a team before any look
/// does, and what told them may have failed on the way: an outage has one id, so asking again queues it once. One read
/// says which webhooks miss which outage, however many servers are offline (`specs/tla/OutageEvents.tla`).
pub(crate) async fn servers_offline<S: Stores>(state: &AppState<S>, told: &[ServerId]) {
    let event = WebhookEventType::ServerOffline;
    let now = state.clock.now();
    let fleet = match state.servers.fleet(Timestamp::from_millis(0)).await {
        Ok(fleet) => fleet,
        Err(error) => return tracing::error!(%event, %error, "a webhook's event was not queued"),
    };
    let is_news = |id: &ServerId, since: Timestamp| told.contains(id) || now.since(since) <= OUTAGE_IS_NEWS;
    let outages: Vec<_> = fleet
        .iter()
        .filter_map(|server| Some((server, server.offline_since?)))
        .filter(|(server, since)| is_news(&server.id, *since))
        .map(|(server, since)| Happened {
            team: server.team.clone(),
            about: format!("{}_{}", server.id, since.as_millis()),
            data_json: serde_json::json!({ "server": server.id.as_str() }).to_string(),
        })
        .collect();
    if outages.is_empty() {
        return;
    }
    if let Err(error) = state.hooks().emit_missing(event, &outages).await {
        tracing::error!(%event, %error, "a webhook's event was not queued");
    }
}

/// `server.hygiene_alert` for `server`, which its last report left needing attention, and has since `since`. Asked with
/// every such report while that is recent, so one whose event was lost on the way is made up for by the next: a turn has
/// one id, and is queued once. Version drift is no part of it: moving the agent to a new release is Weft's own to do.
pub(crate) async fn server_needs_attention<S: Stores>(
    state: &AppState<S>,
    team: &TeamId,
    server: &ServerId,
    since: Timestamp,
) {
    if state.clock.now().since(since) <= Duration::from_millis(HYGIENE_FRESH_MS) {
        let data = serde_json::json!({ "server": server.as_str() }).to_string();
        let about = format!("{server}_{}", since.as_millis());
        note(state, team, WebhookEventType::ServerHygieneAlert, &about, &data).await;
    }
}

/// `deploy.started` for a deploy of `project` whose build was just handed to a server: told once, however many are.
pub(crate) async fn deploy_started<S: Stores>(
    state: &AppState<S>,
    project: &Project,
    deployment: &str,
    branch: &str,
    environment: &str,
) {
    let data = deploy_data(project.name.as_str(), deployment, branch, environment);
    note(state, &project.team, WebhookEventType::DeployStarted, deployment, &data).await;
}

/// What a team is told of the deploy `revision`, which ended: nothing of one still building or skipped.
const fn event_of(revision: &Revision) -> Option<WebhookEventType> {
    match revision.status {
        RevisionStatus::Ready => Some(WebhookEventType::DeploySucceeded),
        RevisionStatus::Failed => Some(WebhookEventType::DeployFailed),
        RevisionStatus::Building | RevisionStatus::Skipped => None,
    }
}

/// `deploy.succeeded` or `deploy.failed` once the deploy `revision` of `project` has ended. Answers whether that is done:
/// `false` when a store failed, and it is to be asked again.
async fn deploy_ended<S: Stores>(state: &AppState<S>, project: &Project, revision: &Revision) -> bool {
    let Some(event) = event_of(revision) else { return true };
    let deployment = revision.id.as_str();
    let environment = revision.environment.as_str();
    let data = deploy_data(project.name.as_str(), deployment, &revision.branch, environment);
    note(state, &project.team, event, deployment, &data).await
}

/// `told_of` for each of `ended`, of whichever team, and then the queue lets go of their builds. A control plane that stops
/// before that, or a store that failed for any of them, leaves them to the next look, which starts what is not started
/// yet and tells their teams once all the same, by the message's id.
pub(crate) async fn deploys_ended<S: Stores>(state: &AppState<S>, ended: Ended) {
    let projects = projects_of(state, &ended).await;
    tell_of(state, &ended, projects).await;
}

/// `deploys_ended` for the one deploy a report ended, whose `project` it may have read.
pub(crate) async fn deploy_reported<S: Stores>(state: &AppState<S>, ended: Ended, project: Option<Project>) {
    match project {
        Some(project) => tell_of(state, &ended, vec![Ok(Some(project))]).await,
        None => deploys_ended(state, ended).await,
    }
}

/// A deployment's project, or none once it is deleted.
type ProjectRead = Result<Option<Project>, weft_ports::ProjectStoreError>;

/// The project of each of `ended`, read once for all that follows its end.
async fn projects_of<S: Stores>(state: &AppState<S>, ended: &Ended) -> Vec<ProjectRead> {
    let mut projects = Vec::with_capacity(ended.0.len());
    for revision in &ended.0 {
        projects.push(state.projects.by_id(&revision.project).await);
    }
    projects
}

async fn tell_of<S: Stores>(state: &AppState<S>, ended: &Ended, projects: Vec<ProjectRead>) {
    let mut all_done = true;
    for (revision, project) in ended.0.iter().zip(projects) {
        all_done &= told_of(state, revision, project).await;
    }
    if all_done && let Err(error) = state.builds().let_go(ended).await {
        tracing::error!(%error, "deploys whose webhooks are queued were not let go of");
    }
}

/// Does all that follows the end of `revision`, and answers whether it is done, its team told: `false` is asked again.
async fn told_of<S: Stores>(state: &AppState<S>, revision: &Revision, project: ProjectRead) -> bool {
    match project {
        Ok(Some(project)) => {
            let told = deploy_ended(state, &project, revision).await;
            crate::http::after_deploy(state, &project, revision).await && told
        }
        Ok(None) => true,
        Err(error) => event_of(revision).is_none_or(|event| {
            tracing::error!(%event, %error, "a webhook's event was not queued");
            false
        }),
    }
}

/// `deploys_ended` for what a look at the queue ended, no report being there to follow: its team's servers read their
/// routing tables again, for one that went live.
pub(crate) async fn found_ended<S: Stores>(state: &AppState<S>, ended: Ended) {
    let projects = projects_of(state, &ended).await;
    for project in projects.iter().flatten().flatten() {
        state.changes.announce(Some(&project.team)).await;
    }
    tell_of(state, &ended, projects).await;
}

/// `deploys_ended` for the deploy whose build `job` was just ended at its time limit, a prebuild's included.
pub(crate) async fn build_ended<S: Stores>(state: &AppState<S>, job: &JobId) {
    let Ok(Some(job)) = state.jobs.get(job).await else { return };
    if !job.kind.is_deploy() && !job.kind.is_ahead() {
        return;
    }
    if let Ok(Some(revision)) = state.deployments().get(job.kind.app().0, job.kind.revision()).await {
        deploys_ended(state, Ended::of(&job, revision)).await;
    }
}

fn deploy_data(project: &str, deployment: &str, branch: &str, environment: &str) -> String {
    serde_json::json!({
        "project": project,
        "deployment": deployment,
        "branch": branch,
        "environment": environment,
    })
    .to_string()
}

fn said(pass: &DeliveryPass) -> Option<String> {
    let DeliveryPass { sent, retrying, gave_up, let_go } = pass;
    let mut parts = Vec::new();
    if *sent > 0 {
        parts.push(format!("{sent} delivered"));
    }
    if *retrying > 0 {
        parts.push(format!("{retrying} to be tried again"));
    }
    if *gave_up > 0 {
        parts.push(format!("{gave_up} given up"));
    }
    if *let_go > 0 {
        parts.push(format!("{let_go} let go of, their end not kept"));
    }
    (!parts.is_empty()).then(|| parts.join("; "))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn says_nothing_of_a_pass_that_did_nothing() {
        assert_eq!(said(&DeliveryPass::default()), None);
        let pass = DeliveryPass { sent: 1, retrying: 2, ..DeliveryPass::default() };
        assert_eq!(said(&pass).as_deref(), Some("1 delivered; 2 to be tried again"));
    }
}
