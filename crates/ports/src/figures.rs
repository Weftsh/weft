//! Where the control plane keeps which deploy decides how much memory an app has set aside (decision 0257,
//! `specs/tla/AppMemory.tla`): with the placements, so whatever keeps those keeps this, under the same lock.

use std::future::Future;

use weft_domain::{AppSay, NotHanded, ProjectId, Wants};

use crate::ServerStoreError;

/// What a deploy gets as it is handed out, and who has the say since.
///
/// - `hand_memory` judges `wants` by `weft_domain::hand` and writes what that says, in one step with every read it is
///   judged by: where the app is, what is set aside for it there, the move of it that holds room, who has the say, and
///   the asking server's room and whether its agent takes figures, as it said last. It answers the figure the deploy is
///   handed out with, or why it is not; then nothing is written. So of apps that ask at once for a server's last room
///   one gets it, and no placement, booking or spread is judged between the look for room and what is set aside.
/// - `says_of` lists who has the say for the apps of `projects`, by project, then environment by name. An app no deploy
///   has the say over is not in it.
///
/// Placing an app gives nobody the say, and deleting its project forgets who had it.
pub trait FigureStore: Send + Sync {
    fn hand_memory(
        &self,
        wants: &Wants,
    ) -> impl Future<Output = Result<Result<u64, NotHanded>, ServerStoreError>> + Send;

    fn says_of(
        &self,
        projects: &[ProjectId],
    ) -> impl Future<Output = Result<Vec<AppSay>, ServerStoreError>> + Send;
}
