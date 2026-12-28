//! When a moving app's visitors are led to its new server (decision 0071, `specs/tla/MovedCertificates.tla`): once that
//! server says it has a certificate for each of the app's names that the old one says it has one for. A server's word
//! leads it there and then, and the moves loop at its next turn. The loop also leads one whose old server is quiet or
//! says nothing of certificates, and one booked a day ago whatever is lacking, which the activity log then says.
//!
//! The old server's word is not taken for "no certificate" while it may be from before the switch: its router names no
//! host of an app it is handing over.
//!
//! The store writes it once, so of two control planes one leads the move, and what the log is to say of it is written in
//! that same step (`specs/tla/StepTold.tla`): a move whose entry cannot be written waits for the loop's next turn.

use std::collections::BTreeSet;
use std::time::Duration;

use weft_domain::{
    Activity, CustomDomain, EnvTarget, Move, OurDomains, Project, ProjectId, Revision, RevisionId,
    ServerApps, ServerId, ServerTls, TeamId, Timestamp, app_names, moves::LEAD_DEADLINE, moves::led::lacking,
};
use weft_ports::{
    Clock, DeploymentStore, DomainStore, Mail, MoveStore, ProjectStore, ServerStoreError, TellsOfMoves, Word,
};

use crate::moving::MoveError;

/// How long after a move's last step a word may still say how things were before it. The old server's agent hears of the
/// step at its next call, twenty seconds later at the most, and its router says what it has every second.
const WORD_SETTLES: Duration = Duration::from_secs(60);

#[derive(Debug)]
pub struct MovesLed<'a, S: ?Sized, P: ?Sized, R: ?Sized, D: ?Sized, A: ?Sized, C: ?Sized> {
    /// The team whose moves these are (decision 0041).
    pub team: &'a TeamId,
    pub servers: &'a S,
    pub projects: &'a P,
    pub deployments: &'a R,
    pub domains: &'a D,
    pub activity: &'a A,
    pub ours: OurDomains<'a>,
    pub clock: &'a C,
}

/// What a move may be led by.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LedBy {
    /// The two servers' words on their certificates alone: on a server's word, and in a control plane's first minute,
    /// as every agent is quiet after an outage of its own (`failover::FAILOVER_GRACE`).
    Certificates,
    /// The old server's silence and the time as well.
    Anything,
}

impl<S, P, R, D, A, C> MovesLed<'_, S, P, R, D, A, C>
where
    S: MoveStore + TellsOfMoves<A> + ?Sized,
    P: ProjectStore + ?Sized,
    R: DeploymentStore + ?Sized,
    D: DomainStore + ?Sized,
    A: ?Sized,
    C: Clock + ?Sized,
{
    /// The team's moves that have switched and are not led, those onto `onto` alone where it is given. One read.
    pub async fn waiting(&self, onto: Option<&ServerId>) -> Result<Vec<Move>, ServerStoreError> {
        let mut moves = self.servers.moving_in(self.team).await?;
        moves.retain(|m| m.waits_to_be_led() && onto.is_none_or(|server| &m.to == server));
        Ok(moves)
    }

    /// Leads each of `waiting` that `by` allows, and says whether it led any. `words` are what the team's servers say
    /// now: none of a server whose agent has been quiet as long as a failover waits (`failover::cutoff`), or has not
    /// said a word for three minutes.
    pub async fn lead(&self, waiting: &[Move], words: &[ServerApps], by: LedBy) -> Result<bool, MoveError> {
        let projects = self.projects.list(self.team).await?;
        let named = self.named(waiting, &projects).await?;
        let mut led = false;
        for (moving, project, names) in named {
            let now = self.clock.now();
            let Some(without) = leads(moving, &names, words, by, now) else { continue };
            led |= match project.filter(|_| !without.is_empty()) {
                Some(project) => {
                    let entry = led_without(project, moving, &without, words, now);
                    let word = Word { entry, mail: Mail::None };
                    self.servers.lead_telling(self.activity, &moving.id, now, &word).await?
                }
                None => self.servers.lead(&moving.id, now).await?,
            };
        }
        Ok(led)
    }

    /// Each of `waiting` with its project, one of the team's `projects`, and the names it answers on: read for all of
    /// them at once. One whose project is gone answers on none.
    async fn named<'m>(
        &self,
        waiting: &'m [Move],
        projects: &'m [Project],
    ) -> Result<Vec<(&'m Move, Option<&'m Project>, Vec<String>)>, MoveError> {
        let moving: Vec<_> =
            waiting.iter().map(|m| (m, projects.iter().find(|p| p.id == m.project))).collect();
        // Each once: a project's production and its previews may both wait.
        let ids = |wanted: fn(&Move) -> bool| -> Vec<ProjectId> {
            let theirs = moving.iter().filter(|(m, _)| wanted(m)).filter_map(|(_, project)| *project);
            theirs.map(|project| project.id.clone()).collect::<BTreeSet<_>>().into_iter().collect()
        };
        let (all, productions) = (ids(|_| true), ids(|m| m.environment == EnvTarget::Production));
        let routed = if all.is_empty() { Vec::new() } else { self.deployments.routed(&all).await? };
        let custom =
            if productions.is_empty() { Vec::new() } else { self.domains.of_projects(&productions).await? };
        let names = |app: EnvTarget, project: &Project| -> Vec<String> {
            let Some(of) = routed.iter().find(|of| of.project == project.id) else { return Vec::new() };
            let its = custom.iter().filter(|(_, owner)| *owner == project.id).map(|(domain, _)| domain);
            let names = names_given(self.ours, project, app, of.production.as_ref(), &of.ready, its);
            names.into_iter().map(|(name, _)| name).collect()
        };
        Ok(moving
            .iter()
            .map(|&(m, project)| (m, project, project.map_or_else(Vec::new, |p| names(m.environment, p))))
            .collect())
    }
}

/// The names `project`'s `app` answers on, its production at `current`, each with the build it shows: `names_given`, for
/// one app, with what it takes read here.
pub(crate) async fn names_of<R, D>(
    (deployments, domains): (&R, &D),
    ours: OurDomains<'_>,
    project: &Project,
    app: EnvTarget,
    current: Option<&RevisionId>,
) -> Result<Vec<(String, Option<RevisionId>)>, MoveError>
where
    R: DeploymentStore + ?Sized,
    D: DomainStore + ?Sized,
{
    let revisions = deployments.revisions(&project.id).await?;
    let custom = match app {
        EnvTarget::Production => domains.list(&project.id).await?,
        EnvTarget::Preview => Vec::new(),
    };
    Ok(names_given(ours, project, app, current, &revisions, &custom))
}

/// The names `project`'s `app` answers on, its production at `current`, each with the build it shows: those Weft gives
/// it by `revisions`, newest first, of which the newest ready one of each branch is enough, and a production's `custom`
/// domains.
fn names_given<'d>(
    ours: OurDomains<'_>,
    project: &Project,
    app: EnvTarget,
    current: Option<&RevisionId>,
    revisions: &[Revision],
    custom: impl IntoIterator<Item = &'d CustomDomain>,
) -> Vec<(String, Option<RevisionId>)> {
    let given = app_names(&project.name, &project.id, current, revisions, ours);
    let its = given.into_iter().filter(|name| name.runs_as == app);
    let mut names: Vec<_> = its.map(|name| (name.host, Some(name.revision))).collect();
    if app == EnvTarget::Production {
        names.extend(custom.into_iter().map(|domain| (domain.to_string(), current.cloned())));
    }
    names
}

/// Whether `moving`, of an app that answers on `names`, is led now: `None` while it waits, or the names its new server
/// lacks a certificate for all the same, of which only the day's end leaves any.
fn leads<'n>(
    moving: &Move,
    names: &'n [String],
    words: &[ServerApps],
    by: LedBy,
    now: Timestamp,
) -> Option<Vec<&'n str>> {
    let anything = by == LedBy::Anything;
    let Some(old) = words.iter().find(|word| word.server == moving.from) else {
        return anything.then(Vec::new);
    };
    let leaves = &old.tls;
    if !leaves.iter().any(|host| names.iter().any(|name| name == host.host())) {
        return (anything && old.at >= moving.changed_at.plus(WORD_SETTLES)).then(Vec::new);
    }
    let nothing = ServerTls::default();
    let takes = tls_of(words, &moving.to).unwrap_or(&nothing);
    let without = lacking(leaves, takes, names.iter().map(String::as_str), now);
    let day_over = anything && now.since(moving.booked_at) >= LEAD_DEADLINE;
    (without.is_empty() || day_over).then_some(without)
}

fn tls_of<'w>(words: &'w [ServerApps], server: &ServerId) -> Option<&'w ServerTls> {
    words.iter().find(|word| &word.server == server).map(|word| &word.tls)
}

/// The entry for `moving`, led a day after its booking though its new server has no certificate for `without`, with
/// what the authority last answered where that server has said so.
fn led_without(
    project: &Project,
    moving: &Move,
    without: &[&str],
    words: &[ServerApps],
    now: Timestamp,
) -> Activity {
    let visitors = match moving.environment {
        EnvTarget::Production => format!("{}'s visitors", project.name),
        EnvTarget::Preview => format!("the visitors of {}'s previews", project.name),
    };
    let said = |name: &str| {
        let host = tls_of(words, &moving.to)?.iter().find(|host| host.host() == name)?;
        host.trouble().map(|trouble| trouble.detail.clone()).filter(|detail| !detail.is_empty())
    };
    let why: Vec<String> = match without {
        [name] => said(name).into_iter().collect(),
        _ => without.iter().filter_map(|name| Some(format!("{name}: {}", said(name)?))).collect(),
    };
    Activity {
        team: moving.team.clone(),
        at: now,
        by: moving.cause.as_str().to_owned(),
        what: format!(
            "{visitors} go to {}, which has no certificate for {} a day after its move began",
            moving.to,
            without.join(", ")
        ),
        why: why.join("; "),
        done: true,
    }
}
