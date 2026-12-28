//! What each of a team's cloud accounts is owed at every look, before the pool is weighed
//! (`specs/tla/ServerLifecycle.tla`, decision 0038), whichever account the autoscaler scales and however each is scaled:
//! a reservation whose provider's answer was lost is found or freed, by listing the provider; a server retired earlier
//! that still stands is destroyed; and a server whose agent never called in by its boot deadline is given up on where
//! scaling is on (a tombstone and its entry in one step, `TellsOfServers::bury_telling`, so that the next look destroys
//! it), and is said to be billed where only a person removes servers. What one account's provider refuses keeps nothing
//! else waiting: it is said once, and mailed where only a person can put it right, as the machine is billed until then.

use weft_domain::{Activity, CloudAccount, CloudKind, CloudServer, ScalingMode, ServerId, ServerPhase};
use weft_domain::{ServerRecord, lost, phase_of, unsettled};
use weft_ports::{
    ActivityStore, AlertStore, Clock, ComputeProvider, Ids, JobQueue, ProjectStore, ProviderError, Sealer,
    ServerStore, TellsOfClouds, TellsOfMoves, TellsOfServers,
};

use crate::autoscale_reads::PoolRows;
use crate::autoscaling::{AUTOSCALER, AutoscaleError, Autoscaling};
use crate::clouds::CloudError;
use crate::clouds_told::of_the_store;

/// What one look at a team's servers came to.
#[derive(Debug, Default)]
pub struct LookedAfter {
    /// The entries it wrote in the team's activity log, in order.
    pub wrote: Vec<Activity>,
    /// What it could not do, and why, a line each: the rest was done all the same.
    pub failed: Vec<String>,
    /// Whether another control plane, or a person, did first what it set out to do, and told of it.
    pub came_second: bool,
}

impl LookedAfter {
    /// Whether it changed something, or another did meanwhile, so that what it read of the pool is out of date.
    pub(crate) fn changed(&self) -> bool {
        self.came_second || self.wrote.iter().any(|entry| entry.done)
    }
}

/// What came of asking again for a retired server to be destroyed.
enum Finished {
    /// It is destroyed, or stands, and the log says so now.
    Told(Activity),
    /// It stands, and the log said so already.
    StandsAsSaid,
    /// Another control plane, or a person, forgot it first.
    ByAnother,
}

/// Something about one server that stands until its provider, or a person, acts.
struct Unfinished<'a> {
    server: &'a ServerId,
    /// What stands, the same at each look, so that it is written once.
    what: String,
    /// The other words it may have been written in, where the provider's answer has changed since.
    other: Option<String>,
    /// What more there is to say of it now: the provider's own words, which may differ at each look.
    detail: String,
    why: String,
    /// Whether it waits for a person, who is mailed.
    mail: bool,
}

impl<Sv, Cl, Q, A, Pr, D, Me, Dp, X, I, C> Autoscaling<'_, Sv, Cl, Q, A, Pr, D, Me, Dp, X, I, C>
where
    Sv: ServerStore
        + weft_ports::EdgeStore
        + TellsOfMoves<A>
        + TellsOfServers<A>
        + weft_ports::TellsOfSpreads<A>,
    Cl: TellsOfClouds<A>,
    Q: JobQueue,
    A: ActivityStore + AlertStore,
    Pr: ProjectStore,
    D: weft_ports::DomainStore,
    Me: weft_ports::MetricStore,
    Dp: weft_ports::DeploymentStore,
    X: Sealer + ?Sized,
    I: Ids + ?Sized,
    C: Clock + ?Sized,
{
    /// Whether by `rows` the upkeep has a cloud, or the stores, to ask for anything.
    pub(crate) fn owes_upkeep(&self, rows: &PoolRows) -> bool {
        let now = self.clock.now();
        rows.made.iter().any(|server| {
            let record = rows.records.iter().find(|record| record.id == server.id);
            unsettled(server, now)
                || phase_of(server, record) == ServerPhase::Retired
                || lost(server, record, now)
        })
    }

    /// The upkeep of every account in `accounts`: what it wrote, and what each provider would not do. `recent` says what
    /// was said already.
    pub(crate) async fn upkeep<'p, P: ComputeProvider + 'p>(
        &self,
        accounts: &[CloudAccount],
        provider_for: impl Fn(CloudKind) -> Option<&'p P>,
        made: &[CloudServer],
        records: &[ServerRecord],
        recent: &[Activity],
    ) -> Result<LookedAfter, AutoscaleError> {
        let mut looked = LookedAfter::default();
        for account in accounts {
            let Some(provider) = provider_for(account.kind) else { continue };
            match self.cloud().settle(provider, account.kind, made, records).await {
                Ok(settled) if settled.is_empty() => {}
                Ok(settled) => {
                    let why =
                        "the cloud's answer to creating it never came, so the cloud was asked what it holds";
                    looked.wrote.push(self.enter(settled.join("; "), why.to_owned(), true, false).await?);
                }
                Err(error) => looked.failed.push(format!("{}: {error}", account.kind.as_str())),
            }
            for server in made.iter().filter(|server| server.kind == account.kind) {
                let record = records.iter().find(|record| record.id == server.id);
                let wrote = if phase_of(server, record) == ServerPhase::Retired {
                    match self.finish_retired(provider, server, recent).await? {
                        Finished::Told(entry) => Some(entry),
                        Finished::StandsAsSaid => None,
                        Finished::ByAnother => {
                            looked.came_second = true;
                            None
                        }
                    }
                } else if lost(server, record, self.clock.now()) {
                    self.give_up_on(account.scaling, server, recent).await?
                } else {
                    None
                };
                looked.wrote.extend(wrote);
            }
        }
        Ok(looked)
    }

    /// A server retired earlier that its provider has not destroyed yet is asked for again. Where the store is what
    /// failed there is nothing to say of the provider, and the next look asks again.
    async fn finish_retired(
        &self,
        provider: &impl ComputeProvider,
        server: &CloudServer,
        recent: &[Activity],
    ) -> Result<Finished, AutoscaleError> {
        let (id, kind) = (&server.id, server.kind.as_str());
        let retired = format!("{id} was retired: it runs no apps and takes none");
        let leave = self.destroy_telling(provider, server, &retired);
        let error = match self.leaving(provider, server, leave).await {
            Ok(told) => return Ok(told.map_or(Finished::ByAnother, Finished::Told)),
            Err(error) if of_the_store(&error) => return Err(error.into()),
            Err(error) => error,
        };
        let mail = waits_for_a_person(&error);
        let refuses = format!("{RETIRED}{id}, which {kind} refuses to destroy");
        let not_yet = format!("{RETIRED}{id}, which {kind} has not destroyed yet");
        let (what, other) = if mail { (refuses, not_yet) } else { (not_yet, refuses) };
        let unfinished = Unfinished {
            server: id,
            what,
            other: Some(other),
            detail: format!(": {error}"),
            why: format!("{retired}, and is billed until it is gone: Weft asks again at every look"),
            mail,
        };
        Ok(self.stands(recent, unfinished).await?.map_or(Finished::StandsAsSaid, Finished::Told))
    }

    /// A server whose agent never called in by its boot deadline: given up on where the autoscaler may remove servers,
    /// and elsewhere said to be billed, with how to remove it. `None` when its agent called in just now, or it has been
    /// said.
    async fn give_up_on(
        &self,
        scaling: ScalingMode,
        server: &CloudServer,
        recent: &[Activity],
    ) -> Result<Option<Activity>, AutoscaleError> {
        let (id, kind) = (&server.id, server.kind.as_str());
        let minutes = weft_domain::BOOT_DEADLINE.as_secs() / 60;
        let never = format!("its agent never called in within {minutes} minutes of its creation");
        let what = match scaling {
            ScalingMode::On => {
                let why = format!("{never}; it will be destroyed");
                let word = self.moving().word(AUTOSCALER, format!("gave up on {id}"), why);
                let (activity, team, now) = (self.activity, self.team, word.entry.at);
                let buried = self.servers.bury_telling(activity, id, team, now, &word).await?;
                return Ok(buried.then_some(word.entry));
            }
            ScalingMode::DryRun => format!("{WOULD_GIVE_UP}{id} and destroy it in {kind}"),
            ScalingMode::Off => format!("{id}{NEVER_CALLED_IN}and stands in {kind} still"),
        };
        let why =
            format!("{never}, and it is billed until it is gone: remove it with `weft servers destroy {id}`");
        let detail = String::new();
        self.stands(recent, Unfinished { server: id, what, other: None, detail, why, mail: true }).await
    }

    /// Writes `unfinished`, unless it is the last word on its server already, in either of its words: a provider that
    /// refuses at one look and does not answer at the next is one trouble. Only what a person has not been mailed of is
    /// written again, once it waits for one.
    async fn stands(
        &self,
        recent: &[Activity],
        unfinished: Unfinished<'_>,
    ) -> Result<Option<Activity>, AutoscaleError> {
        let Unfinished { server, what, other, detail, why, mail } = unfinished;
        let in_other_words =
            |entry: &Activity| other.as_ref().is_some_and(|other| entry.what.starts_with(other));
        let says_it =
            |entry: &Activity| !entry.done && (entry.what.starts_with(&what) || in_other_words(entry));
        let last = recent.iter().find(|entry| names(&entry.what, server));
        let said = last.is_some_and(|entry| says_it(entry) && !(mail && in_other_words(entry)));
        if said {
            return Ok(None);
        }
        Ok(Some(self.enter(format!("{what}{detail}"), why, false, mail).await?))
    }
}

/// Whether `entry` says of one server what stands until its provider, or a person, acts (`Unfinished`): it is no word on the
/// pool, whose last one is found behind it.
pub(crate) fn says_unfinished(entry: &Activity) -> bool {
    let what = &entry.what;
    let of_a_server = what.starts_with(RETIRED) || what.starts_with(WOULD_GIVE_UP);
    !entry.done && (of_a_server || what.find(' ').is_some_and(|at| what[at..].starts_with(NEVER_CALLED_IN)))
}

const RETIRED: &str = "retired ";
const WOULD_GIVE_UP: &str = "would give up on ";
const NEVER_CALLED_IN: &str = " never called in, ";

/// Whether asking again changes nothing until a person acts: the provider answered, and said no.
fn waits_for_a_person(error: &CloudError) -> bool {
    matches!(
        error,
        CloudError::TokenRefused { .. }
            | CloudError::TokenDoesNotOpen
            | CloudError::Provider(ProviderError::Refused(_) | ProviderError::Rejected(_))
    )
}

/// Whether an entry's words name `server`, whole.
fn names(what: &str, server: &ServerId) -> bool {
    what.split(|c: char| !c.is_ascii_alphanumeric() && c != '_').any(|word| word == server.as_str())
}
