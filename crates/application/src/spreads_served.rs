//! A spread starts serving on its server's word (decision 0178, `specs/tla/Spreads.tla`): once the agent there says the
//! production's current revision runs (decision 0097) and that it lacks no certificate the app's home has, the store
//! makes the spread serving by a compare-and-set, and from then Weft's names and the app's other routers send visitors
//! to it. Until then only its own server's routing table names it.
//!
//! A certificate holds a spread up only where its server can get one before it serves, which its router says
//! (`AppsReport::answers_sent_on_challenges`), and only while the home speaks: a home that is quiet needs the spread.

use std::collections::BTreeSet;
use std::time::Duration;

use weft_domain::host_tls::MAX_TLS_HOSTS;
use weft_domain::moves::led::lacking;
use weft_domain::{
    Awake, EnvTarget, OurDomains, Project, ProjectId, RevisionId, ServerApp, ServerApps, ServerTls, Spread,
    SpreadEvent, SpreadPhase,
};
use weft_ports::{
    DeploymentStore, DeploymentStoreError, DomainStore, ServerStore, ServerStoreError, SpreadStore,
};

use crate::deployments::{alias_beside, say_unread};
use crate::moves_led::names_of;
use crate::moving::MoveError;

/// How long a starting spread waits for a name that its server finds no address for. A lookup that failed says the same
/// as a name with no record, and the router looks again every 20 seconds: one that still finds none has no visitors.
const NO_ADDRESS_WAIT: Duration = Duration::from_secs(2 * 60);

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ServedError {
    #[error("where apps run cannot be read right now: {0}")]
    Unavailable(String),
}

impl From<ServerStoreError> for ServedError {
    fn from(error: ServerStoreError) -> Self {
        Self::Unavailable(error.to_string())
    }
}

impl From<DeploymentStoreError> for ServedError {
    fn from(error: DeploymentStoreError) -> Self {
        Self::Unavailable(error.to_string())
    }
}

impl From<MoveError> for ServedError {
    fn from(error: MoveError) -> Self {
        Self::Unavailable(error.to_string())
    }
}

#[derive(Debug)]
pub struct SpreadsServed<'a, S: ?Sized, R: ?Sized, D: ?Sized> {
    pub servers: &'a S,
    pub deployments: &'a R,
    pub domains: &'a D,
    pub ours: OurDomains<'a>,
}

/// What a server has just said, and what it is judged beside.
#[derive(Debug, Clone, Copy)]
pub struct Said<'a> {
    pub word: &'a ServerApps,
    /// Whether its router answers an authority's challenge sent on to it, and so can get a certificate while its
    /// spread starts.
    pub answers_sent_on: bool,
    /// The team's projects.
    pub projects: &'a [Project],
    /// What the team's servers say now, none of one whose agent has been quiet as long as a failover waits.
    pub words: &'a [ServerApps],
}

impl<S, R, D> SpreadsServed<'_, S, R, D>
where
    S: SpreadStore + ServerStore + ?Sized,
    R: DeploymentStore + ?Sized,
    D: DomainStore + ?Sized,
{
    /// The spreads starting on the server that said `word`, of the apps it names. One read.
    pub async fn starting(&self, word: &ServerApps) -> Result<Vec<Spread>, ServedError> {
        let named: BTreeSet<ProjectId> = word.apps.iter().map(|app| app.project.clone()).collect();
        let mut spreads = self.servers.spreads_of(&Vec::from_iter(named)).await?;
        spreads.retain(|s| s.server == word.server && s.phase == SpreadPhase::Starting);
        Ok(spreads)
    }

    /// Takes what a server has just `said`: each of the spreads `starting` there whose production's current revision it
    /// says runs, and which lacks no certificate its home has, is made serving. The projects it made serving; a word of
    /// another revision, or of one waking or frozen, makes none, nor does one of an app whose production does not read back:
    /// a later word does.
    pub async fn said(&self, said: Said<'_>, starting: &[Spread]) -> Result<Vec<ProjectId>, ServedError> {
        let mut served = Vec::new();
        for spread in starting {
            let runs = |app: &&ServerApp| app.project == spread.project && app.awake == Awake::Running;
            let running = said.word.apps.iter().filter(runs);
            let running: Vec<_> = running.filter_map(|app| RevisionId::parse(&app.revision).ok()).collect();
            let Some(first) = running.first() else { continue };
            let Some(alias) = alias_beside(self.deployments, &spread.project, first).await? else {
                say_unread(&spread.project, "whether its spread runs what it serves");
                continue;
            };
            let Some(current) = alias.current() else { continue };
            if running.contains(current)
                && !self.lacks_a_certificate(said, spread, current).await?
                && self.servers.advance_spread(&spread.project, &spread.server, SpreadEvent::Serve).await?
            {
                served.push(spread.project.clone());
            }
        }
        Ok(served)
    }

    /// Whether the server that `said` this lacks a certificate that the home of `spread`'s app says it has, for a name
    /// that shows its live build, `current`. No other name counts: a spread answers for that build alone.
    async fn lacks_a_certificate(
        &self,
        said: Said<'_>,
        spread: &Spread,
        current: &RevisionId,
    ) -> Result<bool, ServedError> {
        if !said.answers_sent_on {
            return Ok(false);
        }
        let Some(project) = said.projects.iter().find(|p| p.id == spread.project) else { return Ok(false) };
        let placed = self.servers.placements_of(std::slice::from_ref(&project.id)).await?;
        let home = placed.iter().find(|p| p.environment == EnvTarget::Production).map(|p| &p.server);
        let Some(home) = said.words.iter().find(|word| Some(&word.server) == home) else {
            return Ok(false);
        };
        let stores = (self.deployments, self.domains);
        let names = names_of(stores, self.ours, project, EnvTarget::Production, Some(current)).await?;
        let live = names.iter().filter(|(_, shows)| shows.as_ref() == Some(current));
        let live = live.map(|(name, _)| name.as_str());
        let lacks = lacking(&home.tls, &said.word.tls, live, said.word.at);
        let waited = said.word.at.since(spread.made_at) >= NO_ADDRESS_WAIT;
        let excused =
            |name: &str| left_out(&said.word.tls, name) || (waited && said.word.tls.finds_no_address(name));
        Ok(!lacks.into_iter().all(excused))
    }
}

/// Whether `tls` may say nothing of `name` only because it holds as many hosts as are kept of one word.
fn left_out(tls: &ServerTls, name: &str) -> bool {
    tls.iter().count() >= MAX_TLS_HOSTS && tls.iter().all(|host| host.host() != name)
}

#[cfg(test)]
#[path = "spreads_served_tests.rs"]
mod tests;
