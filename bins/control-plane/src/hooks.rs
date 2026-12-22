//! Outbound Standard Webhooks as the control plane runs them (decision 0209): the poster and signer behind the
//! use case, the loop that sends due deliveries every half minute, and the places a lifecycle event is queued.
//!
//! `deploy.started` is queued when a deploy is handed to a server (`http::agent::claim_one`). `deploy.succeeded`
//! and `deploy.failed` are queued when that deploy's build is reported (`http::agent::report`, and the claim
//! that fails before it starts because its variables will not open). `server.offline` is queued when a server
//! is told offline (`offline::look_at_every_server`). A rebuild, a prebuild and a run queue nothing.

use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;

use weft_adapter_crypto::StandardWebhooks;
use weft_adapter_fetch::HttpWebhooks;
use weft_application::{DeliveryPass, Webhooks, WebhooksError};
use weft_domain::{ProjectId, Revision, RevisionStatus, ServerId, TeamId, Timestamp, WebhookEventType};
use weft_ports::{Clock, Ids, Sealer, WebhookPostError, WebhookPoster, WebhookSigner};

use crate::state::{AppState, Stores};

/// How often the outbox is looked at: a delivery is attempted within half a minute of being due.
pub const EVERY: Duration = Duration::from_secs(30);

/// How many passes one look makes at most, while each is full: what is due goes out at once, and a look still ends.
const MOST_PASSES: usize = 10;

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
            poster: &*self.webhook_poster,
            signer: &*self.webhook_signer,
            seal: &*self.sealer,
            ids: &*self.ids,
            clock: &*self.clock,
        }
    }
}

/// A poster that connects only to public addresses, or one that fails every delivery when it cannot start.
pub(crate) fn poster() -> Arc<dyn PostWebhook> {
    match HttpWebhooks::new() {
        Ok(poster) => Arc::new(poster),
        Err(error) => {
            eprintln!("webhooks: the poster did not start: {error}");
            Arc::new(PosterDown)
        }
    }
}

/// The signer for `whsec_` secrets.
pub(crate) fn signer() -> Arc<dyn WebhookSigner> {
    Arc::new(StandardWebhooks)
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

/// Sends what is due, a pass after another while each is full.
pub async fn send<S: Stores>(state: &AppState<S>) -> Result<DeliveryPass, WebhooksError> {
    let mut sent = DeliveryPass::default();
    for _ in 0..MOST_PASSES {
        let pass = state.hooks().deliver().await?;
        sent = sent.and(&pass);
        if !pass.is_full() {
            break;
        }
    }
    Ok(sent)
}

/// Sends due deliveries every `EVERY` until the process stops.
pub async fn run<S: Stores>(state: AppState<S>) {
    loop {
        tokio::time::sleep(EVERY).await;
        match send(&state).await {
            Ok(pass) => {
                if let Some(said) = said(&pass) {
                    eprintln!("webhooks: {said}");
                }
            }
            Err(error) => eprintln!("webhooks: {error}"),
        }
    }
}

/// Queues `event`, which happened to `about`, for the team's endpoints that subscribe to it. A failure is logged and does
/// not fail the caller.
pub(crate) async fn note<S: Stores>(
    state: &AppState<S>,
    team: &TeamId,
    event: WebhookEventType,
    about: &str,
    data_json: &str,
) {
    if let Err(error) = state.hooks().emit(team, event, about, data_json).await {
        eprintln!("webhooks: {event}: {error}");
    }
}

/// `server.offline` for `server`, told `at`.
pub(crate) async fn server_went_offline<S: Stores>(
    state: &AppState<S>,
    team: &TeamId,
    server: &ServerId,
    at: Timestamp,
) {
    let data = serde_json::json!({ "server": server.as_str() }).to_string();
    let about = format!("{server}_{}", at.as_millis());
    note(state, team, WebhookEventType::ServerOffline, &about, &data).await;
}

/// `deploy.started` for a deploy just handed to a server.
pub(crate) async fn deploy_started<S: Stores>(
    state: &AppState<S>,
    team: &TeamId,
    project: &str,
    deployment: &str,
    branch: &str,
    environment: &str,
) {
    note(
        state,
        team,
        WebhookEventType::DeployStarted,
        deployment,
        &deploy_data(project, deployment, branch, environment),
    )
    .await;
}

/// `deploy.succeeded` or `deploy.failed` when `deploy` is a deploy's own build and the revision has finished.
/// A rebuild, a prebuild still building, and a skipped push queue nothing.
pub(crate) async fn deploy_reported<S: Stores>(
    state: &AppState<S>,
    team: &TeamId,
    deploy: bool,
    revision: &Revision,
) {
    if !deploy {
        return;
    }
    let event = match revision.status {
        RevisionStatus::Ready => WebhookEventType::DeploySucceeded,
        RevisionStatus::Failed => WebhookEventType::DeployFailed,
        RevisionStatus::Building | RevisionStatus::Skipped => return,
    };
    let name = project_name(state, team, &revision.project).await;
    let data = deploy_data(&name, revision.id.as_str(), &revision.branch, revision.environment.as_str());
    note(state, team, event, revision.id.as_str(), &data).await;
}

async fn project_name<S: Stores>(state: &AppState<S>, team: &TeamId, project: &ProjectId) -> String {
    let Ok(projects) = state.projects().list(team).await else {
        return project.as_str().to_owned();
    };
    projects
        .into_iter()
        .find(|found| &found.id == project)
        .map(|found| found.name.as_str().to_owned())
        .unwrap_or_else(|| project.as_str().to_owned())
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
