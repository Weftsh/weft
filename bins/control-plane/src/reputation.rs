//! The reputation check as the control plane runs it (decision 0089): Google's Web Risk, when the operator gave its
//! key, asked about each production every half hour while its project is new and daily after, by a loop that looks
//! once a minute. When each was last asked about is kept here, in memory: a control plane that starts again asks about
//! each once more. Every control plane that runs asks on its own; a takedown is one conditional write, so two that
//! take the same project down agree, and neither undoes a restore (`specs/tla/Takedown.tla`).

use std::collections::BTreeMap;
use std::future::Future;
use std::pin::Pin;
use std::time::Duration;

use weft_application::{AbuseError, ReputationCheck, ReputationPass};
use weft_domain::reputation::Threat;
use weft_domain::{OurDomains, ProjectId, Timestamp};
use weft_ports::{ReputationError, UrlReputation};

use crate::state::{AppState, Stores};

/// How often the loop looks for addresses due to be asked about.
pub const EVERY: Duration = Duration::from_secs(60);

/// Web Risk, or whatever the control plane was given in its place, behind one object-safe trait.
pub trait CheckUrls: Send + Sync {
    fn listed<'a>(
        &'a self,
        url: &'a str,
    ) -> Pin<Box<dyn Future<Output = Result<Vec<Threat>, ReputationError>> + Send + 'a>>;
}

impl<T: UrlReputation> CheckUrls for T {
    fn listed<'a>(
        &'a self,
        url: &'a str,
    ) -> Pin<Box<dyn Future<Output = Result<Vec<Threat>, ReputationError>> + Send + 'a>> {
        Box::pin(UrlReputation::listed(self, url))
    }
}

/// The port over what the control plane holds.
struct Held<'a>(&'a dyn CheckUrls);

impl UrlReputation for Held<'_> {
    async fn listed(&self, url: &str) -> Result<Vec<Threat>, ReputationError> {
        self.0.listed(url).await
    }
}

/// One pass: each production due asked about, and each one listed taken down unless the operator put it back. Every
/// routing table and the names loop hear of a takedown at once. Nothing is asked when the operator gave no key.
pub async fn pass<S: Stores>(
    state: &AppState<S>,
    checked: &mut BTreeMap<ProjectId, Timestamp>,
) -> Result<ReputationPass, AbuseError> {
    let Some(reputation) = state.reputation.as_deref() else { return Ok(ReputationPass::default()) };
    let check = ReputationCheck {
        store: &*state.reports,
        projects: &*state.projects,
        deployments: &*state.deployments,
        reputation: &Held(reputation),
        activity: &*state.activity,
        clock: &*state.clock,
        ours: OurDomains { platform: &state.domains.platform, previews: &state.domains.previews },
    };
    let pass = check.run(checked).await?;
    if !pass.taken_down.is_empty() {
        state.changes.announce(None).await;
    }
    Ok(pass)
}

/// Runs a pass every [`EVERY`] until the process stops, saying in its log what it took down and what stopped it.
pub async fn run<S: Stores>(state: AppState<S>) {
    let mut checked = BTreeMap::new();
    loop {
        match pass(&state, &mut checked).await {
            Ok(pass) => {
                for url in &pass.taken_down {
                    tracing::warn!(%url, "the reputation check took an address down: Google's Web Risk lists it");
                }
            }
            Err(error) => tracing::error!(%error, "the reputation check was not made"),
        }
        tokio::time::sleep(EVERY).await;
    }
}
