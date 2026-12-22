//! What each of a team's cloud accounts is owed at every look, before the pool is weighed
//! (`specs/tla/ServerLifecycle.tla`, decision 0038), whichever account the autoscaler scales and however each is scaled:
//! a reservation whose provider's answer was lost is found or freed, by listing the provider; a server retired earlier
//! that still stands is destroyed; and a server whose agent never called in by its boot deadline is given up on where
//! scaling is on (a tombstone, `ServerStore::bury`, so that the next look destroys it), and is said to be billed where
//! only a person removes servers. What one account's provider refuses keeps nothing else waiting: it is said once, and
//! mailed where only a person can put it right, as the machine is billed until then.

use weft_domain::{Activity, CloudAccount, CloudKind, CloudServer, ScalingMode, ServerId, ServerPhase};
use weft_domain::{ServerRecord, lost, phase_of};
use weft_ports::{
    ActivityStore, AlertStore, Clock, CloudStore, ComputeProvider, Ids, JobQueue, PoolStep, ProjectStore,
    ProviderError, Sealer, TellsOfThePool,
};

use crate::autoscaling::{AUTOSCALER, AutoscaleError, Autoscaling};
use crate::clouds::CloudError;
use crate::moving_steps::saying;

/// What one look at a team's servers came to.
#[derive(Debug, Default)]
pub struct LookedAfter {
    /// The entries it wrote in the team's activity log, in order.
    pub wrote: Vec<Activity>,
    /// What it could not do, and why, a line each: the rest was done all the same.
    pub failed: Vec<String>,
}

impl LookedAfter {
    /// Whether it changed something, so that what it read of the pool is out of date.
    pub(crate) fn changed(&self) -> bool {
        self.wrote.iter().any(|entry| entry.done)
    }
}

/// Something about one server that stands until its provider, or a person, acts.
struct Unfinished<'a> {
    server: &'a ServerId,
    /// What stands, the same at each look, so that it is written once.
    what: String,
    /// What more there is to say of it now: the provider's own words, which may differ at each look.
    detail: String,
    why: String,
    /// Whether it waits for a person, who is mailed.
    mail: bool,
}

impl<Sv, Cl, Q, A, Pr, D, Me, Dp, X, I, C> Autoscaling<'_, Sv, Cl, Q, A, Pr, D, Me, Dp, X, I, C>
where
    Sv: TellsOfThePool<A> + weft_ports::EdgeStore,
    Cl: CloudStore,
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
    /// The upkeep of every account in `accounts`: what it wrote, and what each provider would not do. What still stands
    /// is taken out of `recent`, so that the last word on the pool is found behind it.
    pub(crate) async fn upkeep<'p, P: ComputeProvider + 'p>(
        &self,
        accounts: &[CloudAccount],
        provider_for: impl Fn(CloudKind) -> Option<&'p P>,
        made: &[CloudServer],
        records: &[ServerRecord],
        recent: &mut Vec<Activity>,
    ) -> Result<LookedAfter, AutoscaleError> {
        let mut looked = LookedAfter::default();
        for account in accounts {
            let Some(provider) = provider_for(account.kind) else { continue };
            match self.cloud().settle(provider, account.kind, made, records).await {
                Ok(settled) if settled.is_empty() => {}
                Ok(settled) => {
                    let why =
                        "the cloud's answer to creating it never came, so the cloud was asked what it holds";
                    // ast-grep-ignore: entry-written-apart (what its provider's list says)
                    looked.wrote.push(self.enter(settled.join("; "), why.to_owned(), true, false).await?);
                }
                Err(error) => looked.failed.push(format!("{}: {error}", account.kind.as_str())),
            }
            for server in made.iter().filter(|server| server.kind == account.kind) {
                let record = records.iter().find(|record| record.id == server.id);
                let wrote = if phase_of(server, record) == ServerPhase::Retired {
                    self.finish_retired(provider, server, recent).await?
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

    /// A server retired earlier that its provider has not destroyed yet is asked for again.
    async fn finish_retired(
        &self,
        provider: &impl ComputeProvider,
        server: &CloudServer,
        recent: &mut Vec<Activity>,
    ) -> Result<Option<Activity>, AutoscaleError> {
        let (id, kind) = (&server.id, server.kind.as_str());
        let retired = retired(id);
        let Err(error) = self.destroy_server(provider, server).await else {
            return self.say_destroyed(server).await.map(Some);
        };
        let mail = waits_for_a_person(&error);
        let not_yet = if mail { "refuses to destroy" } else { "has not destroyed yet" };
        let unfinished = Unfinished {
            server: id,
            what: format!("retired {id}, which {kind} {not_yet}"),
            detail: format!(": {error}"),
            why: format!("{retired}, and is billed until it is gone: Weft asks again at every look"),
            mail,
        };
        self.stands(recent, unfinished).await
    }

    /// Retires `id`, one of `made` that drains and runs no apps, for `why`, and has its provider destroy it: the
    /// entries it wrote, none where another control plane, or a person, got there first. No store can undo what a
    /// provider did, so the log says why before the provider is asked. What the provider says against it is said, and
    /// mailed, by the next look, which asks again (`finish_retired`).
    pub(crate) async fn retire_and_destroy(
        &self,
        provider: &impl ComputeProvider,
        made: &[CloudServer],
        id: &ServerId,
        why: String,
    ) -> Result<Vec<Activity>, AutoscaleError> {
        let Some(server) = made.iter().find(|server| &server.id == id) else { return Ok(Vec::new()) };
        let retire = PoolStep::Retire { server: id, drain: false };
        let says = saying(format!("retired {id}, to remove it"), why);
        let Some((_, entry)) = self.moving().take(retire, AUTOSCALER, says).await? else {
            return Ok(Vec::new());
        };
        let mut wrote = vec![entry];
        if self.destroy_server(provider, server).await.is_ok() {
            wrote.push(self.say_destroyed(server).await?);
        }
        Ok(wrote)
    }

    /// That `server`, which was retired, is gone.
    async fn say_destroyed(&self, server: &CloudServer) -> Result<Activity, AutoscaleError> {
        let what = format!("destroyed {} in {}", server.id, server.kind.as_str());
        // ast-grep-ignore: entry-written-apart (its provider did it; why it was to go was written as it was retired)
        self.enter(what, retired(&server.id), true, false).await
    }

    /// A server whose agent never called in by its boot deadline: given up on where the autoscaler may remove servers,
    /// and elsewhere said to be billed, with how to remove it. `None` when its agent called in just now, or it has been
    /// said.
    async fn give_up_on(
        &self,
        scaling: ScalingMode,
        server: &CloudServer,
        recent: &mut Vec<Activity>,
    ) -> Result<Option<Activity>, AutoscaleError> {
        let (id, kind) = (&server.id, server.kind.as_str());
        let minutes = weft_domain::BOOT_DEADLINE.as_secs() / 60;
        let never = format!("its agent never called in within {minutes} minutes of its creation");
        let what = match scaling {
            ScalingMode::On => {
                let bury = PoolStep::Bury { server: id, team: self.team, now: self.clock.now() };
                let says = saying(format!("gave up on {id}"), format!("{never}; it will be destroyed"));
                let given_up = self.moving().take(bury, AUTOSCALER, says).await?;
                return Ok(given_up.map(|(_, entry)| entry));
            }
            ScalingMode::DryRun => format!("would give up on {id} and destroy it in {kind}"),
            ScalingMode::Off => format!("{id} never called in, and stands in {kind} still"),
        };
        let why =
            format!("{never}, and it is billed until it is gone: remove it with `weft servers destroy {id}`");
        self.stands(recent, Unfinished { server: id, what, detail: String::new(), why, mail: true }).await
    }

    /// Writes `unfinished`, unless it is the last word on its server already.
    async fn stands(
        &self,
        recent: &mut Vec<Activity>,
        unfinished: Unfinished<'_>,
    ) -> Result<Option<Activity>, AutoscaleError> {
        let Unfinished { server, what, detail, why, mail } = unfinished;
        let says_it = |entry: &Activity| !entry.done && entry.what.starts_with(&what);
        let said = recent.iter().find(|entry| names(&entry.what, server)).is_some_and(says_it);
        recent.retain(|entry| !(names(&entry.what, server) && says_it(entry)));
        if said {
            return Ok(None);
        }
        Ok(Some(self.enter(format!("{what}{detail}"), why, false, mail).await?))
    }
}

/// Why `server` goes, or has gone, in the log's words.
fn retired(server: &ServerId) -> String {
    format!("{server} was retired: it runs no apps and takes none")
}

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
