//! What a team is told as something of its goes down and comes back: a server (decisions 0074 and 0177), a production
//! (decision 0055), an app taken down for abuse (decision 0089), a server whose apps a release broke (decision 0069). Each is told once however many control planes look,
//! because the store keeps what it was last told and lets one of them alone change it. So the telling is written with
//! that change, in one step: made first, a store that failed before the entry was written, or a control plane that
//! stopped, left an outage nobody was ever told of, since every later look found it told already.

use std::future::Future;

use weft_domain::abuse::Takedown;
use weft_domain::{Activity, Check, ProjectId, Rollout, ServerId, Standing, TeamId, Timestamp, UptimeChange};

use crate::{
    AbuseStore, AbuseStoreError, RolloutStore, RolloutStoreError, ServerStoreError, UptimeStore,
    UptimeStoreError,
};

/// What a team is told: its entry in the activity log, and what becomes of its mail.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Word {
    pub entry: Activity,
    pub mail: Mail,
}

impl Word {
    /// `entry`, mailed as it is from the moment it is about.
    pub fn mailed(entry: Activity) -> Self {
        let mail = Mail::From { alert: entry.clone(), due: entry.at };
        Self { entry, mail }
    }
}

/// What a word mails, to a team with a confirmed address: nothing goes in the outbox of one without.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Mail {
    /// Nothing: the activity log alone says so.
    None,
    /// `alert`, from `due` on (decision 0196: a server is given time to come back first).
    From {
        alert: Activity,
        due: Timestamp,
    },
    End(EndOf),
}

/// The end of what an earlier alert said. The team's alerts whose words begin with `begins`, none of them mailed to
/// anyone yet, are taken back, and there is nothing to mail then. With none to take back, `alert` is mailed from `due`
/// on, if there is one and `incident` was last mailed at `since` or later (`AlertStore::note_incident`): nobody is
/// mailed the end of what they were never mailed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EndOf {
    pub begins: String,
    pub incident: String,
    pub since: Timestamp,
    pub alert: Option<Activity>,
    pub due: Timestamp,
}

/// What each server's team was last told of it, changed with the word that tells it (`specs/tla/ServerOffline.tla`),
/// by the store that keeps the servers. `A` is the activity log, which it keeps too: the change and the word are made
/// in one step, both or neither, so that what could not be told is there to be told by the next look.
///
/// Each says whether it told the team, so of control planes looking at once one alone does, and each judges the server
/// as the store holds it then, not as the caller read it. The word is of `server`'s team, and an agent's call
/// (`ServerStore::seen`) never changes what the team was told.
///
/// - `went_offline` keeps `last`, the call the word says was the last, as `offline_since`, only if it still is, the
///   team was told nothing since the server was last online, and the server is not retired.
/// - `failed`, asked by a failover whose move took, keeps `last`, the call its failure was judged by, only if the team
///   was told nothing and the server is not retired, whatever its agent has done since.
/// - `came_back` clears `offline_since` only if it is `since`, the call the word counts from, and the agent has called
///   after `cutoff` and after it.
///
/// And what each server's standing becomes, with the word that says so (`specs/tla/StepTold.tla`): `stand_telling` takes
/// what `ServerStore::stand` takes, changes what it changes by the same rules, spreads included, and writes the word in
/// that step. A server that was not to stand so tells nobody. `bury_telling` does the same for `ServerStore::bury`: a
/// server that has a record already, as its agent called in or it was given up on before, tells nobody.
pub trait TellsOfServers<A: ?Sized>: Send + Sync {
    fn went_offline(
        &self,
        activity: &A,
        server: &ServerId,
        last: Timestamp,
        word: &Word,
    ) -> impl Future<Output = Result<bool, ServerStoreError>> + Send;

    fn failed(
        &self,
        activity: &A,
        server: &ServerId,
        last: Timestamp,
        word: &Word,
    ) -> impl Future<Output = Result<bool, ServerStoreError>> + Send;

    fn came_back(
        &self,
        activity: &A,
        server: &ServerId,
        since: Timestamp,
        cutoff: Timestamp,
        word: &Word,
    ) -> impl Future<Output = Result<bool, ServerStoreError>> + Send;

    fn stand_telling(
        &self,
        activity: &A,
        server: &ServerId,
        from: Standing,
        to: Standing,
        autoscaler: bool,
        word: &Word,
    ) -> impl Future<Output = Result<bool, ServerStoreError>> + Send;

    fn bury_telling(
        &self,
        activity: &A,
        server: &ServerId,
        team: &TeamId,
        now: Timestamp,
        word: &Word,
    ) -> impl Future<Output = Result<bool, ServerStoreError>> + Send;
}

/// What recording a check came to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Recorded {
    /// The check is kept, and the change it made, if any, was told in the word given.
    Kept(Option<UptimeChange>),
    /// Nothing is kept yet: the check makes this change, and no word given tells of it. Record it again with one.
    Untold {
        change: UptimeChange,
        /// Whether production had answered a check before (`UptimeStanding::ever_healthy`).
        ever_healthy: bool,
    },
}

/// Each project's checks kept, and its production's standing moved by them, with the word that tells of a change
/// (`specs/tla/Uptime.tla`). `A` is the activity log, kept in the same store.
///
/// `record` keeps `check` and applies it to the project's standing in one compare-and-set (`UptimeStanding::apply`): a
/// change to down opens an outage, a change to up closes the open one. A check for a minute no newer than the newest
/// applied is kept and changes nothing; a minute keeps the first check recorded for it. A check that changes the
/// standing is kept only with `told`, that very change and its word, in one step, all or none; another check applied
/// meanwhile may have made it another change, or none. It then forgets checks and claims from more than
/// `KEPT_UPTIME_CHECKS` before `check.at`, and outages that ended more than `KEPT_OUTAGES` before it.
pub trait TellsOfUptime<A>: UptimeStore {
    fn record(
        &self,
        activity: &A,
        project: &ProjectId,
        check: &Check,
        told: Option<&(UptimeChange, Word)>,
    ) -> impl Future<Output = Result<Recorded, UptimeStoreError>> + Send;
}

/// A project taken down by the reputation check and put back by the operator (`specs/tla/Takedown.tla`), each with the
/// word that tells its team, in one step, both or neither: a pass that finds the project down, and an operator who asks
/// again and hears that it is not, tell nobody. `A` is the activity log, kept in the same store.
///
/// - `take_down_unless_cleared` is the check's: made only while the project is up and the operator has not restored it
///   (`OperatorHasTheLastWord`), judged as it is written; it closes the project's open reports as
///   `AbuseStore::take_down` does. True when it took the project down.
/// - `restore` puts a project back, and from then the check leaves it alone; false when it was not down.
pub trait TellsOfTakedowns<A: ?Sized>: AbuseStore {
    fn take_down_unless_cleared(
        &self,
        activity: &A,
        takedown: &Takedown,
        word: &Word,
    ) -> impl Future<Output = Result<bool, AbuseStoreError>> + Send;

    fn restore(
        &self,
        activity: &A,
        project: &ProjectId,
        word: &Word,
    ) -> impl Future<Output = Result<bool, AbuseStoreError>> + Send;
}

/// The agent rollout saved with the word of what the save changes: a server that turned unhealthy because the release
/// broke its apps (`specs/tla/RolloutTold.tla`). `A` is the activity log, kept in the same store.
///
/// `save_telling` saves as `RolloutStore::save` does, and writes `word` in the same step, both or neither: a save that
/// another came before tells nobody, and a word that cannot be written leaves the rollout as it was.
pub trait TellsOfRollout<A: ?Sized>: RolloutStore {
    fn save_telling(
        &self,
        activity: &A,
        rollout: &Rollout,
        revision: Option<u64>,
        word: &Word,
    ) -> impl Future<Output = Result<Option<u64>, RolloutStoreError>> + Send;
}
