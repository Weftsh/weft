//! The start of a drain (decisions 0071 and 1459, `specs/tla/WhoDrains.tla`): what may refuse it, and the server
//! standing drained for whoever asks. What was looked at first is only ever a reason to try: the store has the server
//! drain only while it still stands as it did then, so a person whose look was overtaken looks again.

use weft_domain::{Move, MoveCause, Placement, ServerId, Standing};
use weft_ports::{
    ActivityStore, Clock, DeploymentStore, DomainStore, Ids, MoveStore, ProjectStore, ServerStore,
    SpreadStore, TellsOfMoves, TellsOfServers, Word,
};

use crate::moving::{Drained, MoveError, Moving};
use crate::only_builds::BuildsKept;

/// How many times a person's drain looks again while the server starts or stops draining under it.
const MOST_LOOKS: usize = 8;

impl<S, P, A, D, I, C> Moving<'_, S, P, A, D, I, C>
where
    S: ServerStore + MoveStore + SpreadStore + TellsOfMoves<A> + TellsOfServers<A> + ?Sized,
    P: ProjectStore + ?Sized,
    A: ActivityStore + ?Sized,
    D: DomainStore + ?Sized,
    I: Ids + ?Sized,
    C: Clock + ?Sized,
{
    /// A person drains `server`: it takes no new apps, and its apps move to the team's other servers, one at a
    /// time. Refused when its first app fits nowhere, any of them has its only build there, or an app is moving onto
    /// it, leaving it as it was. Draining it again carries on, and takes over a drain of the autoscaler's.
    pub async fn drain<R: DeploymentStore + ?Sized>(
        &self,
        server: &str,
        by: &str,
        builds: &BuildsKept<'_, R>,
    ) -> Result<Drained, MoveError> {
        self.drain_for(server, MoveCause::Drain, by, "", builds).await
    }

    /// A drain for `cause`. The autoscaler's never drains the team's last active server, one that drains already or one
    /// an app is leaving for memory (and then does nothing: `ServerStore::stand` holds it to that, whatever was booked
    /// since), and moves no production a custom domain pins. `why` is its reason, which the entry of its beginning gives.
    pub async fn drain_for<R: DeploymentStore + ?Sized>(
        &self,
        server: &str,
        cause: MoveCause,
        by: &str,
        why: &str,
        builds: &BuildsKept<'_, R>,
    ) -> Result<Drained, MoveError> {
        let autoscaler = cause == MoveCause::Autoscaler;
        for _ in 0..MOST_LOOKS {
            let record = self.record(server).await?;
            let moving = self.servers.moving_in(self.team).await?;
            if let Some(arriving) = moving.iter().find(|m| m.to == record.id && m.phase.under_way()) {
                // Refused rather than moved twice: it would arrive only to move off again, or fit nowhere then.
                let app = self.app(&arriving.project, arriving.environment).await?;
                return Err(MoveError::Arriving { server: record.id.to_string(), app });
            }
            let placed = self.apps_on(&record.id).await?;
            let apps = placed.len();
            let active = record.standing == Standing::Active;
            if autoscaler && (!active || leaves_for_memory(&record.id, &moving)) {
                return Ok(Drained { server: record.id, apps, moving: None, told: None });
            }
            if active && apps > 0 {
                // Refused before it stops taking apps: a drain that could move nothing would only strand it.
                self.target_for_next(&record.id, cause).await?;
                // Every app, not the first alone: the drain could never empty it. One leaving already goes on.
                let leaving = |p: &&Placement| moving.iter().any(|m| m.phase.holds_room() && m.of(p));
                self.all_can_go(&record.id, placed.iter().filter(|p| !leaving(p)), builds).await?;
            }
            let word = self.begins(&record.id, apps, autoscaler, by, why);
            // From where it was seen to stand. One that drains already does so from here on for the person who asks.
            let (is, to) = (record.standing, Standing::Draining);
            let stands = match &word {
                Some(word) => {
                    self.servers.stand_telling(self.activity, &record.id, is, to, autoscaler, word).await?
                }
                None => self.servers.stand(&record.id, is, to, autoscaler).await?,
            };
            if stands {
                let first = if apps > 0 { self.next(&record.id, cause, by, builds).await } else { Ok(None) };
                let moving = first.or_else(waits_for_the_bucket)?;
                return Ok(Drained { server: record.id, apps, moving, told: word.map(|word| word.entry) });
            }
            if autoscaler {
                return Ok(Drained { server: record.id, apps, moving: None, told: None });
            }
        }
        Err(MoveError::Unavailable(format!("{server} keeps starting and stopping to drain")))
    }

    /// What is told as a drain of `server`, which runs `apps`, begins: nothing of a person's while it runs any, since its
    /// first move says it.
    fn begins(&self, server: &ServerId, apps: usize, autoscaler: bool, by: &str, why: &str) -> Option<Word> {
        let none = || self.word(by, format!("drained {server}, which runs no apps"), String::new());
        let moves_off = || {
            let how = "its apps move to the team's other servers, one at a time";
            self.word(by, format!("draining {server} to remove it: {how}"), why.to_owned())
        };
        if apps == 0 { Some(none()) } else { autoscaler.then(moves_off) }
    }
}

/// What `unbooked`, the first move of a drain that stands by now, comes to. The bucket is asked for the app again as it is
/// booked, and may not say what it said before: that refuses the drain no more. It waits, as at every later turn
/// (`drain_on`), and whoever asked for it is told that it stands.
fn waits_for_the_bucket(unbooked: MoveError) -> Result<Option<Move>, MoveError> {
    match unbooked {
        MoveError::BucketUnread | MoveError::BuildsNotInBucket { .. } => Ok(None),
        unbooked => Err(unbooked),
    }
}

/// Whether an app is leaving `server` for more memory, and does not run on its target yet.
fn leaves_for_memory(server: &ServerId, moves: &[Move]) -> bool {
    moves.iter().any(|m| m.cause == MoveCause::Memory && &m.from == server && m.phase.under_way())
}
