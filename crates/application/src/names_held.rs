//! What a names pass leaves as it is: the names that hang on a row that does not read back, one that a newer release wrote,
//! say. Every other name is brought up to date, and nothing is recorded that would let go of where a held one leads
//! (`specs/tla/EdgeGivenBack.tla`).

use std::collections::{BTreeMap, BTreeSet};

use weft_domain::{EnvTarget, ProjectId, TeamId, ZoneChange};
use weft_ports::{
    AbuseStore, ChallengeStore, DeploymentStore, Dns, EdgeStore, MoveStore, ProjectStore, PublishedNameStore,
    ServerStore, SpreadStore,
};

use crate::names::{Names, NamesError, Wanted};

/// Whose row does not read back.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum HeldBack {
    /// A team's edge, on which every name of the team hangs.
    Edge(TeamId),
    /// What a project's production serves, on which its production name hangs.
    Production(ProjectId),
}

/// Whose a name is, and the app whose process serves it (`AppName::runs_as`).
#[derive(Debug, Clone)]
pub(crate) struct Whose {
    pub(crate) team: TeamId,
    pub(crate) project: ProjectId,
    pub(crate) runs_as: EnvTarget,
}

/// The names a pass holds back, and what they are about.
#[derive(Debug, Default)]
pub(crate) struct Held<'a> {
    pub(crate) names: BTreeSet<&'a str>,
    /// Why, by whose row does not read back.
    pub(crate) why: BTreeMap<HeldBack, String>,
    teams: BTreeSet<&'a TeamId>,
    apps: BTreeSet<(&'a ProjectId, EnvTarget)>,
}

impl<'a> Held<'a> {
    fn hold(&mut self, name: &'a str, whose: &'a Whose, row: HeldBack, why: String) {
        self.names.insert(name);
        self.why.insert(row, why);
        self.teams.insert(&whose.team);
        self.apps.insert((&whose.project, whose.runs_as));
    }

    /// Whether one of `team`'s names is among them.
    pub(crate) fn any_of(&self, team: &TeamId) -> bool {
        self.teams.contains(team)
    }

    /// Whether a name of the app (`project` in `environment`) is.
    pub(crate) fn any_of_app(&self, project: &ProjectId, environment: EnvTarget) -> bool {
        self.apps.contains(&(project, environment))
    }
}

impl<P, D, S, N, A> Names<'_, P, D, S, N, A>
where
    P: ProjectStore,
    D: DeploymentStore,
    S: ServerStore + MoveStore + SpreadStore + EdgeStore + ChallengeStore + PublishedNameStore,
    N: Dns,
    A: AbuseStore,
{
    /// Which of `changes` come of a team's edge or a production's alias that does not read back: a list leaves it out, so
    /// the team would seem to have no edge, or the production to serve nothing. Asked for alone it fails, and the name
    /// stays where it is. Where nothing changes, nothing is asked. A database that does not answer fails the pass.
    ///
    /// Of a build's row nothing is asked: one left out takes its preview name, as it takes its route, even where an older
    /// ready build of the branch reads. A routing table takes the same newest one of each branch, so neither is served.
    pub(crate) async fn held_back<'a>(
        &self,
        changes: &'a [ZoneChange],
        wanted: &'a Wanted,
    ) -> Result<Held<'a>, NamesError> {
        let mut held = Held::default();
        let edgeless = |whose: &&Whose| !wanted.edges.contains_key(&whose.team);
        let named = |change: &'a ZoneChange| {
            Some((change.name.as_str(), wanted.names.get(&change.name).filter(edgeless)?))
        };
        let moved: Vec<(&str, &Whose)> = changes.iter().filter_map(named).collect();
        let teams: BTreeSet<&TeamId> = moved.iter().map(|(_, whose)| &whose.team).collect();
        if !teams.is_empty() {
            let edges = self.servers.edges_of(&teams.into_iter().cloned().collect::<Vec<_>>()).await?;
            for (name, whose) in moved {
                if let Some(Err(unread)) = edges.get(&whose.team) {
                    held.hold(name, whose, HeldBack::Edge(whose.team.clone()), unread.to_string());
                }
            }
        }
        for change in changes {
            let Some(whose) = wanted.unserved.get(&change.name) else { continue };
            let Err(unread) = self.deployments.alias(&whose.project).await else { continue };
            // Which does not say why it failed. This leaves out a row that does not read back, and fails where the
            // database does not answer.
            self.deployments.routed(std::slice::from_ref(&whose.project)).await?;
            let row = HeldBack::Production(whose.project.clone());
            held.hold(&change.name, whose, row, unread.to_string());
        }
        Ok(held)
    }
}
