//! The moves no agent takes through (decision 0071, `specs/tla/UnroutedMoves.tla`). An agent sees a move by the routes
//! its table names, and says each step as it reaches it. An app with no deployment that worked, or one the operator
//! took down, is in no table: neither server sees its move, so each waited out its deadline, which stopped the drain it
//! was part of, and the next drain began with the same app. Nothing of such an app runs anywhere, so there is nothing to
//! stage, stop or start: the moves loop takes its move to the end itself.
//!
//! And a move whose target never says it runs the app, as when the app crashes at every start, goes on once it has
//! waited `START_DEADLINE`: the app is placed there already, and both servers would otherwise take no other move. One
//! that switched without being led is led.

use weft_domain::{
    EnvTarget, Move, MoveEvent, Revision, RevisionStatus, START_DEADLINE, Timestamp, only_build_here,
    routed_as,
};
use weft_ports::{
    AbuseStore, AbuseStoreError, ActivityStore, Clock, DeploymentStore, DeploymentStoreError, DomainStore,
    Ids, MoveStore, ProjectStore, ServerStore, SpreadStore,
};

use crate::moving::{MoveError, Moving, moved};

/// What says whether anything of an app is routed, and whether its builds are kept anywhere but where they were made.
#[derive(Debug)]
pub struct Unrouted<'a, R: ?Sized, B: ?Sized> {
    pub deployments: &'a R,
    pub abuse: &'a B,
    /// Whether the team has a bucket, which keeps its builds; `None` when that could not be read.
    pub bucket: Option<bool>,
}

impl From<DeploymentStoreError> for MoveError {
    fn from(error: DeploymentStoreError) -> Self {
        Self::Unavailable(error.to_string())
    }
}

impl From<AbuseStoreError> for MoveError {
    fn from(error: AbuseStoreError) -> Self {
        Self::Unavailable(error.to_string())
    }
}

impl<S, P, A, D, I, C> Moving<'_, S, P, A, D, I, C>
where
    S: ServerStore + MoveStore + SpreadStore + ?Sized,
    P: ProjectStore + ?Sized,
    A: ActivityStore + ?Sized,
    D: DomainStore + ?Sized,
    I: Ids + ?Sized,
    C: Clock + ?Sized,
{
    /// Takes each of the team's moves of an app nothing routes to its end, and says whether it moved any. One whose
    /// build is under way waits for it: a deploy that works is routed, and the agents take it from there. One taken
    /// down whose only build is on the server it leaves (it came from a folder, and the team has no bucket) stays, as
    /// it would if it were routed: put back, it would have nothing to run. Where that cannot be told now, its move waits.
    pub async fn carry_unrouted<R, B>(&self, apps: Unrouted<'_, R, B>) -> Result<bool, MoveError>
    where
        R: DeploymentStore + ?Sized,
        B: AbuseStore + ?Sized,
    {
        let mut changed = false;
        for moving in self.servers.moving().await?.iter().filter(|m| &m.team == self.team) {
            let revisions = apps.deployments.revisions(&moving.project).await?;
            let alias = apps.deployments.alias(&moving.project).await?;
            let routed = routed_as(moving.environment, alias.current(), &revisions);
            let down = apps.abuse.takedown_of(&moving.project).await?.is_some();
            if !(down || routed.is_empty()) || building(&revisions, moving.environment) {
                continue;
            }
            let only_here =
                if moving.phase.holds_room() { only_build_here(apps.bucket, &routed) } else { Some(false) };
            changed |= match only_here {
                Some(true) => {
                    let from = &moving.from;
                    let why =
                        format!("it is taken down, and only {from} has the build of the folder it came from");
                    self.cancel(moving, &why).await?
                }
                Some(false) => self.carry(moving, down).await?,
                None => false,
            };
        }
        Ok(changed)
    }

    /// Takes `moving` through every step it has left. Each is a compare-and-set, so where one was taken meanwhile, or
    /// the move ended, it goes on from there at the next turn.
    async fn carry(&self, moving: &Move, down: bool) -> Result<bool, MoveError> {
        let mut phase = moving.phase;
        for event in [MoveEvent::Stage, MoveEvent::Switch, MoveEvent::Start, MoveEvent::End] {
            let Some(next) = phase.after(event) else { continue };
            if !self.servers.advance(&moving.id, event, self.clock.now(), None).await? {
                return Ok(phase != moving.phase);
            }
            phase = next;
        }
        let app = self.app(&moving.project, moving.environment).await?;
        let why = if down { "it is taken down" } else { "it has no deployment that worked" };
        self.log(moving.cause.as_str(), moved(&app, moving), format!("nothing of it runs: {why}")).await?;
        Ok(true)
    }

    /// Goes on with a move whose target has had `START_DEADLINE` to run the app and has not said it does.
    pub(crate) async fn start_unreported(&self, moving: &Move) -> Result<bool, MoveError> {
        if !self.servers.advance(&moving.id, MoveEvent::Start, self.clock.now(), None).await? {
            return Ok(false);
        }
        let app = self.app(&moving.project, moving.environment).await?;
        let what = format!("{app} moved to {}, where it has not started", moving.to);
        let minutes = START_DEADLINE.as_secs() / 60;
        let why = format!("{minutes} minutes since it left {}; its logs say why", moving.from);
        self.log(moving.cause.as_str(), what, why).await?;
        Ok(true)
    }

    /// Leads a move that has switched and was not led then: whoever switched it stopped right after or could not write
    /// it, or is of a release that leads no move.
    pub(crate) async fn lead_unled(&self, moving: &Move, now: Timestamp) -> Result<(), MoveError> {
        if moving.waits_to_be_led() {
            self.servers.lead(&moving.id, now).await?;
        }
        Ok(())
    }
}

/// Whether a build of the app is queued or under way.
fn building(revisions: &[Revision], app: EnvTarget) -> bool {
    // ast-grep-ignore: app-by-what-a-deploy-was-made-as -- one still building is not promoted yet: it is that alone.
    revisions.iter().any(|r| r.status == RevisionStatus::Building && r.environment == app)
}
