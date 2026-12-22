//! The reputation check (decision 0089): each production's name on the platform domain asked about at Google's Web
//! Risk, every half hour while its project is new and daily after, and taken down at once when it is listed, unless
//! the operator looked at it and put it back (`specs/tla/Takedown.tla`).

use std::collections::{BTreeMap, BTreeSet};

use weft_domain::abuse::{Takedown, TakenDownBy};
use weft_domain::reputation::{check_due, listing_reason};
use weft_domain::{Activity, OurDomains, ProjectId, Timestamp};
use weft_ports::{Clock, DeploymentStore, ProjectStore, TellsOfTakedowns, UrlReputation, Word};

use crate::abuse::AbuseError;

/// Who the activity log names for a takedown the check made.
pub const REPUTATION_CHECK: &str = "reputation check";

/// What one pass did: every address it asked about, and those it took down.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ReputationPass {
    pub asked: Vec<String>,
    pub taken_down: Vec<String>,
}

#[derive(Debug)]
pub struct ReputationCheck<'a, A, P, D, R, V, C: ?Sized> {
    pub store: &'a A,
    pub projects: &'a P,
    pub deployments: &'a D,
    pub reputation: &'a R,
    pub activity: &'a V,
    pub clock: &'a C,
    pub ours: OurDomains<'a>,
}

impl<A, P, D, R, V, C> ReputationCheck<'_, A, P, D, R, V, C>
where
    A: TellsOfTakedowns<V>,
    P: ProjectStore,
    D: DeploymentStore,
    R: UrlReputation,
    V: Send + Sync,
    C: Clock + ?Sized,
{
    /// One pass over every project with something in production and not taken down, asking about each name that is
    /// due. `checked` is when each was last asked about, which the caller keeps in memory: a control plane that
    /// starts again asks about every name once. Web Risk refusing or not answering ends the pass, as a takedown that
    /// could not be kept does, and the next asks again about what this one did not see to the end.
    pub async fn run(
        &self,
        checked: &mut BTreeMap<ProjectId, Timestamp>,
    ) -> Result<ReputationPass, AbuseError> {
        let now = self.clock.now();
        let down: BTreeSet<ProjectId> =
            self.store.taken_down().await?.into_iter().map(|t| t.project).collect();
        let projects = self.projects.all().await?;
        checked.retain(|id, _| projects.iter().any(|p| &p.id == id));
        let platform = self.ours.platform.trim_end_matches('.');
        let mut pass = ReputationPass::default();
        for project in projects {
            if down.contains(&project.id)
                || !check_due(project.created_at, checked.get(&project.id).copied(), now)
            {
                continue;
            }
            let alias = self.deployments.alias(&project.id).await.map_err(unavailable)?;
            if alias.current().is_none() {
                continue;
            }
            let scope = weft_domain::project_scope(&project.id);
            let host = weft_domain::production_host(&project.name, &scope, platform);
            let url = format!("https://{host}/");
            let threats = self.reputation.listed(&url).await?;
            pass.asked.push(url.clone());
            if threats.is_empty() {
                checked.insert(project.id, now);
                continue;
            }
            let reason = listing_reason(&url, &threats);
            let takedown = Takedown { project: project.id.clone(), by: TakenDownBy::Check, reason, at: now };
            let word = Word::mailed(Activity {
                team: project.team.clone(),
                at: now,
                by: REPUTATION_CHECK.to_owned(),
                what: format!("took {} down", project.name),
                why: takedown.said(),
                done: true,
            });
            if self.store.take_down_unless_cleared(self.activity, &takedown, &word).await? {
                pass.taken_down.push(url);
            }
            checked.insert(project.id, now);
        }
        Ok(pass)
    }
}

fn unavailable(error: impl std::fmt::Display) -> AbuseError {
    AbuseError::Unavailable(error.to_string())
}

#[cfg(test)]
#[path = "abuse_check_tests.rs"]
mod tests;
