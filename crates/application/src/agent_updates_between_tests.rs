//! Another control plane saves the rollout between this one's read and its save (`specs/tla/AgentUpdate.tla`,
//! `specs/tla/RolloutTold.tla`).

use weft_ports::{RolloutStore, RolloutStoreError};

use super::told::runs_it;
use super::*;

/// What the other one saves.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Theirs {
    /// The rollout with the kill switch pressed.
    Killed,
    /// What this one is about to, its word with it: it heard the same server.
    TheSame,
}

/// A store in which it saves first, once it is said what.
#[derive(Default)]
struct SavedBetween {
    inner: MemoryRollouts,
    theirs: Mutex<Option<Theirs>>,
}

impl SavedBetween {
    fn saves_first(&self, theirs: Theirs) {
        *self.theirs.lock().unwrap() = Some(theirs);
    }

    async fn kill(&self, ours: &Rollout, revision: Option<u64>) -> Result<(), RolloutStoreError> {
        let stored = self.inner.current().await?.map(|(rollout, _)| rollout);
        let mut killed = stored.unwrap_or_else(|| Rollout::new(ours.version.clone(), ours.started_at));
        killed.kill();
        self.inner.save(&killed, revision).await?.unwrap();
        Ok(())
    }
}

impl RolloutStore for SavedBetween {
    async fn current(&self) -> Result<Option<(Rollout, u64)>, RolloutStoreError> {
        self.inner.current().await
    }

    async fn save(&self, rollout: &Rollout, revision: Option<u64>) -> Result<Option<u64>, RolloutStoreError> {
        let theirs = self.theirs.lock().unwrap().take();
        if theirs.is_some() {
            self.kill(rollout, revision).await?;
        }
        self.inner.save(rollout, revision).await
    }
}

impl TellsOfRollout<MemoryActivity> for SavedBetween {
    async fn save_telling(
        &self,
        activity: &MemoryActivity,
        rollout: &Rollout,
        revision: Option<u64>,
        word: &Word,
    ) -> Result<Option<u64>, RolloutStoreError> {
        let theirs = self.theirs.lock().unwrap().take();
        match theirs {
            Some(Theirs::Killed) => self.kill(rollout, revision).await?,
            Some(Theirs::TheSame) => {
                self.inner.save_telling(activity, rollout, revision, word).await?.unwrap();
            }
            None => {}
        }
        self.inner.save_telling(activity, rollout, revision, word).await
    }
}

#[test]
fn never_tells_a_server_to_take_a_release_another_control_plane_halted_in_the_meantime() {
    let world = with_store(SavedBetween::default());
    world.rollouts.saves_first(Theirs::Killed);
    assert_eq!(world.claim(&server(1), "1.3.0", None), None, "read again after losing the save: halted");
    let (stored, _) = block_on(world.rollouts.current()).unwrap().unwrap();
    assert!(stored.halted);
    assert!(stored.taken().is_empty(), "the server is not recorded as having taken it, and was not told to");
}

/// `NeverTwice` and `SaidIsHeard`: whatever the other one saved first, the team is told, and once.
#[test]
fn control_planes_that_hear_of_broken_apps_at_once_tell_the_team_once() {
    for theirs in [Theirs::Killed, Theirs::TheSame] {
        let (world, canary) = runs_it(with_store(SavedBetween::default()));
        world.rollouts.saves_first(theirs);
        assert_eq!(world.says_broke(&canary, &["prj_shop"]).unwrap(), Some(Instruction::GoBack));
        assert_eq!(world.whys().len(), 1, "{theirs:?}");
        let halted = world.rollout().halted_because;
        assert_eq!(halted.is_some_and(|why| why.contains("weft agents halt")), theirs == Theirs::Killed);
    }
}
