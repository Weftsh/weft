//! What becomes of a server Weft made in a cloud, told to its team in the store's step that writes it down
//! (`specs/tla/ServerTold.tla`): both are made or neither, so a store that fails in between, or a control plane that
//! stops, leaves the server as it was, and the next look asks the provider again and tells of it then.

use weft_domain::{
    Activity, CloudAccount, CloudKind, CloudServer, Headroom, MachineId, ServerRecord, kept_unlisted,
    machine_name, unsettled,
};
use weft_ports::{
    ActivityStore, AlertStore, Clock, CloudStore, ComputeProvider, DeploymentStore, DomainStore, EdgeStore,
    Ids, JobQueue, Machine, MetricStore, ProjectStore, Sealer, ServerStore, TellsOfClouds, TellsOfMoves,
    TellsOfServers, TellsOfSpreads, Word,
};

use crate::autoscale_moves::Did;
use crate::autoscaling::{AUTOSCALER, AutoscaleError, Autoscaling};
use crate::clouds::{CLOUD_TAG, CloudError, Clouds};
use crate::server_install::Release;
use crate::server_upkeep::LookedAfter;

/// What a provider's lists say of a server whose making it never answered (`Clouds::unanswered`).
pub(crate) struct Learned<'r> {
    pub(crate) row: &'r CloudServer,
    /// The machine it made; `None` where it has none, so that the place is to be freed.
    pub(crate) machine: Option<MachineId>,
    /// What settling it does, in the words the team reads.
    pub(crate) what: String,
}

impl<S: CloudStore, X: Sealer + ?Sized, I: Ids + ?Sized, C: Clock + ?Sized> Clouds<'_, S, X, I, C> {
    /// What the provider's lists say of the reservations among `rows` whose answer never came, changing nothing: one
    /// whose machine is there is that server; one whose machine is not there is to be freed, unless the team's
    /// `records`, every one of them, say that its agent called in and it is not retired since (`kept_unlisted`).
    /// Tagged machines with no reservation are left alone: another Weft may share the account.
    pub(crate) async fn unanswered<'r>(
        &self,
        provider: &impl ComputeProvider,
        kind: CloudKind,
        rows: &'r [CloudServer],
        records: &[ServerRecord],
    ) -> Result<Vec<Learned<'r>>, CloudError> {
        let now = self.clock.now();
        // Only this team's: another team's reservation is not in this account, and would be freed as "not
        // found" while its machine runs in its own (`ServerLifecycle.tla`, `must-fail-crossteam`).
        let open: Vec<&CloudServer> =
            rows.iter().filter(|r| &r.team == self.team && r.kind == kind && unsettled(r, now)).collect();
        if open.is_empty() {
            return Ok(Vec::new());
        }
        let (_, token) = self.account(kind).await?;
        let named = |machines: &[Machine], row: &CloudServer| {
            machines.iter().find(|m| m.name == machine_name(&row.id)).map(|m| m.id.clone())
        };
        let mut machines = provider.list(&token, CLOUD_TAG).await?;
        // A list is read a page at a time, and one read as another machine is removed can miss a machine between two
        // pages: only one that two lists miss was never made.
        if open.iter().any(|row| named(&machines, row).is_none()) {
            machines.extend(provider.list(&token, CLOUD_TAG).await?);
        }
        let learned = open.into_iter().filter_map(|row| {
            let record = records.iter().find(|record| record.id == row.id);
            let (id, kind, machine) = (&row.id, kind.as_str(), named(&machines, row));
            let what = match (&machine, record) {
                (Some(_), _) => format!("found {id}: {kind} made it, though its answer was lost"),
                (None, record) if kept_unlisted(record, now) => return None,
                (None, Some(_)) => format!("freed {id}'s place: {kind} has it no more"),
                (None, None) => format!("freed {id}'s place: {kind} never made it"),
            };
            Some(Learned { row, machine, what })
        });
        Ok(learned.collect())
    }
}

impl<Sv, Cl, Q, A, Pr, D, Me, Dp, X, I, C> Autoscaling<'_, Sv, Cl, Q, A, Pr, D, Me, Dp, X, I, C>
where
    Sv: ServerStore + EdgeStore + TellsOfMoves<A> + TellsOfServers<A> + TellsOfSpreads<A>,
    Cl: TellsOfClouds<A>,
    Q: JobQueue,
    A: ActivityStore + AlertStore,
    Pr: ProjectStore,
    D: DomainStore,
    Me: MetricStore,
    Dp: DeploymentStore,
    X: Sealer + ?Sized,
    I: Ids + ?Sized,
    C: Clock + ?Sized,
{
    /// One server more in `account`, where Weft keeps `made`, because of `why`, within the team's plan as it stood at the
    /// start of the look and, counted as it is kept, now: what came of it, or `None` when another control plane (or a
    /// person) got there first. An error is the store's, once the machine is made: its place stays reserved, and a later
    /// look finds it.
    pub(crate) async fn scale_out(
        &self,
        provider: &impl ComputeProvider,
        account: &CloudAccount,
        made: &[CloudServer],
        release: &Release<'_>,
        why: &str,
    ) -> Result<Option<Did>, AutoscaleError> {
        let kind = account.kind;
        let making = async { self.cloud().make(provider, kind, release, self.plan?).await };
        let not_added = match making.await {
            Ok((row, machine)) => {
                let kept = u32::try_from(made.len()).unwrap_or(u32::MAX).saturating_add(1);
                let told = self.added_telling(account, (&row, &machine.id), kept, why).await?;
                return Ok(told.map(Did::Told));
            }
            Err(CloudError::AtLimit { .. }) => return Ok(None),
            // Written once, as a hold at the limit is: the next entry about it is the one that adds the server.
            Err(CloudError::NeedsPlan(why)) => {
                format!("held back from adding a server in {}: {why}", kind.as_str())
            }
            Err(error) => format!("could not add a server in {}: {error}", kind.as_str()),
        };
        Ok(Some(Did::ToTell(not_added, false)))
    }

    /// Records that the provider made `machine` for the reservation `row`, the account then keeping `kept` servers, with
    /// the entry that says so and `why`, mailed as well near or at the account's limit (decision 0100): the entry, or
    /// `None` where another control plane settled it first, and told of it.
    pub(crate) async fn added_telling(
        &self,
        account: &CloudAccount,
        (row, machine): (&CloudServer, &MachineId),
        kept: u32,
        why: &str,
    ) -> Result<Option<Activity>, CloudError> {
        let mut word = self.moving().word(AUTOSCALER, account.added(row.id.as_str(), kept), why.to_owned());
        if Headroom::of(kept, account.max_servers) != Headroom::Room {
            word = Word::mailed(word.entry);
        }
        let told = self.clouds.created_telling(self.activity, self.team, &row.id, machine, &word).await?;
        Ok(told.then_some(word.entry))
    }

    /// Settles the reservations in `made` whose provider's answer never came, each with an entry of its own, which goes
    /// to `looked` as it is written: so where one fails, those before it are told of all the same, and the next look
    /// settles the rest. One that another control plane, or a person, settled first is not told of again.
    pub(crate) async fn settle_telling(
        &self,
        provider: &impl ComputeProvider,
        kind: CloudKind,
        (made, records): (&[CloudServer], &[ServerRecord]),
        looked: &mut LookedAfter,
    ) -> Result<(), CloudError> {
        for Learned { row, machine, what } in self.cloud().unanswered(provider, kind, made, records).await? {
            let why = "the cloud's answer to creating it never came, so the cloud was asked what it holds";
            let word = self.moving().word(AUTOSCALER, what, why.to_owned());
            let (log, team, id) = (self.activity, self.team, &row.id);
            let told = match &machine {
                Some(machine) => self.clouds.created_telling(log, team, id, machine, &word).await?,
                None => self.clouds.freed_telling(log, team, id, &word).await?,
            };
            if told {
                looked.wrote.push(word.entry);
            } else {
                looked.came_second = true;
            }
        }
        Ok(())
    }

    /// Destroys `server`, retired already, and forgets it with the entry that says so and `why`: the entry, or `None`
    /// where another control plane (or a person) forgot it first, and told of it. For `leaving` to do, as every step
    /// that takes a server away.
    pub(crate) async fn destroy_telling(
        &self,
        provider: &impl ComputeProvider,
        server: &CloudServer,
        why: &str,
    ) -> Result<Option<Activity>, CloudError> {
        self.cloud().unmake(provider, server).await?;
        let what = format!("destroyed {} in {}", server.id, server.kind.as_str());
        let word = self.moving().word(AUTOSCALER, what, why.to_owned());
        let told = self.clouds.forget_telling(self.activity, self.team, &server.id, &word).await?;
        Ok(told.then_some(word.entry))
    }

    /// Retires `server`, which is drained and runs no apps, and destroys it, because of `why`: what it did, or `None`
    /// when another control plane (or a person) got there first.
    pub(crate) async fn retire_and_destroy(
        &self,
        provider: &impl ComputeProvider,
        server: &CloudServer,
        why: &str,
    ) -> Result<Option<Did>, AutoscaleError> {
        let id = &server.id;
        let leave = async {
            if !self.servers.retire(id).await? {
                return Ok(None);
            }
            match self.destroy_telling(provider, server, why).await {
                Ok(told) => Ok(told.map(Did::Told)),
                Err(error) if of_the_store(&error) => Err(error.into()),
                // What its provider says against it is said, and mailed, by the upkeep of the next look.
                Err(_) => Ok(Some(Did::ToTell(format!("retired {id}, to remove it"), true))),
            }
        };
        match self.leaving(provider, server, leave).await {
            // The address came to it since the look began: the next one keeps it.
            Err(AutoscaleError::Clouds(CloudError::InEdge { .. })) => Ok(None),
            Err(AutoscaleError::Clouds(error)) if !of_the_store(&error) => {
                Ok(Some(Did::ToTell(format!("kept {id}, which runs no apps: {error}"), false)))
            }
            left => left,
        }
    }
}

/// Whether Weft's own store failed, which says nothing of what the provider did: its words are `CloudError::Provider`.
pub(crate) fn of_the_store(error: &CloudError) -> bool {
    matches!(error, CloudError::Unavailable(_))
}
