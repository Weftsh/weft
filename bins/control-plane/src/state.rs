//! What every request handler shares: the ports, wired once at start.

use std::sync::Arc;

use weft_application::Projects;
use weft_domain::TeamId;
use weft_ports::{Clock, Ids, ProjectStore};

use crate::config::Config;

pub struct AppState<P> {
    pub projects: Arc<P>,
    pub ids: Arc<dyn Ids>,
    pub clock: Arc<dyn Clock>,
    pub platform_domain: String,
    pub token: String,
    /// One team until GitHub sign-in lands: everyone with the token acts for it.
    pub team: TeamId,
}

impl<P: ProjectStore> AppState<P> {
    pub fn new(projects: P, ids: impl Ids + 'static, clock: impl Clock + 'static, config: &Config) -> Self {
        Self {
            projects: Arc::new(projects),
            ids: Arc::new(ids),
            clock: Arc::new(clock),
            platform_domain: config.platform_domain.clone(),
            token: config.token.clone(),
            team: TeamId::first(),
        }
    }

    pub fn projects(&self) -> Projects<'_, P, dyn Ids, dyn Clock> {
        Projects { store: &self.projects, ids: &*self.ids, clock: &*self.clock }
    }
}

impl<P> Clone for AppState<P> {
    fn clone(&self) -> Self {
        Self {
            projects: Arc::clone(&self.projects),
            ids: Arc::clone(&self.ids),
            clock: Arc::clone(&self.clock),
            platform_domain: self.platform_domain.clone(),
            token: self.token.clone(),
            team: self.team.clone(),
        }
    }
}

impl<P> std::fmt::Debug for AppState<P> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AppState")
            .field("platform_domain", &self.platform_domain)
            .field("team", &self.team)
            .finish_non_exhaustive()
    }
}
