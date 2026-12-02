//! What every request handler shares: the ports, wired once at start.

use std::sync::Arc;

use weft_application::{Deployments, Projects};
use weft_contracts::Domains;
use weft_domain::TeamId;
use weft_ports::{Clock, DeploymentStore, Ids, ProjectStore};

use crate::config::Config;

/// The branch whose ready builds go live. One per project, configurable once projects carry settings.
pub const PRODUCTION_BRANCH: &str = "main";

pub struct AppState<P, D> {
    pub projects: Arc<P>,
    pub deployments: Arc<D>,
    pub ids: Arc<dyn Ids>,
    pub clock: Arc<dyn Clock>,
    pub domains: Domains,
    pub token: String,
    /// One team until GitHub sign-in lands: everyone with the token acts for it.
    pub team: TeamId,
}

impl<P: ProjectStore, D: DeploymentStore> AppState<P, D> {
    pub fn new(
        projects: P,
        deployments: D,
        ids: impl Ids + 'static,
        clock: impl Clock + 'static,
        config: &Config,
    ) -> Self {
        Self {
            projects: Arc::new(projects),
            deployments: Arc::new(deployments),
            ids: Arc::new(ids),
            clock: Arc::new(clock),
            domains: Domains {
                platform: config.platform_domain.clone(),
                previews: config.previews_domain.clone(),
            },
            token: config.token.clone(),
            team: TeamId::first(),
        }
    }

    pub fn projects(&self) -> Projects<'_, P, dyn Ids, dyn Clock> {
        Projects { store: &self.projects, ids: &*self.ids, clock: &*self.clock }
    }

    pub fn deployments(&self) -> Deployments<'_, D, dyn Ids, dyn Clock> {
        Deployments { store: &self.deployments, ids: &*self.ids, clock: &*self.clock }
    }
}

impl<P, D> Clone for AppState<P, D> {
    fn clone(&self) -> Self {
        Self {
            projects: Arc::clone(&self.projects),
            deployments: Arc::clone(&self.deployments),
            ids: Arc::clone(&self.ids),
            clock: Arc::clone(&self.clock),
            domains: self.domains.clone(),
            token: self.token.clone(),
            team: self.team.clone(),
        }
    }
}

impl<P, D> std::fmt::Debug for AppState<P, D> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AppState")
            .field("domains", &self.domains)
            .field("team", &self.team)
            .finish_non_exhaustive()
    }
}
