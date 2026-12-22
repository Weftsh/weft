//! Pruning what the image builder keeps and no build uses (decision 0192): after every build job, every so often
//! while the server is idle, and at every look that finds the disk under its floor, before any build kept here is
//! removed and before any app is stopped. Between the two, the builder gives up what the next builds would start from.

use std::sync::PoisonError;
use std::time::{Duration, Instant};

use crate::Agent;

/// How often the store is pruned while no job is worked on, for what a build stopped with the agent left.
const EVERY: Duration = Duration::from_secs(60 * 60);

impl Agent {
    /// Prunes the image builder's store, where this server builds images. Whether it may have freed disk.
    pub(crate) fn prune_images(&self) -> bool {
        let Some(images) = self.images.as_deref() else { return false };
        images.prune_unused();
        *self.images_pruned.lock().unwrap_or_else(PoisonError::into_inner) = Some(Instant::now());
        true
    }

    /// Has the image builder give up what makes its next builds fast, until the disk is above its floor (decision 0220):
    /// whether it gave up any.
    pub(crate) fn free_images(&self) -> bool {
        self.images.as_deref().is_some_and(|images| images.make_room(&|| self.floor.refusal().is_none()))
    }

    /// Prunes the image builder's store when it was not pruned in the last hour, while no job is worked on.
    pub(crate) fn prune_images_if_due(&self) {
        if self.images.is_none() {
            return;
        }
        let due = self
            .images_pruned
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .is_none_or(|at| at.elapsed() >= EVERY);
        if due {
            self.prune_images();
        }
    }
}
