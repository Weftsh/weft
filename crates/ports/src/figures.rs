//! Where the control plane keeps which deploy decides how much memory an app has set aside (decision 0257,
//! `specs/tla/AppMemory.tla`): with the placements, so whatever keeps those keeps this, under the same lock.

use std::future::Future;

use weft_domain::{AppSay, EnvTarget, Handed, NotHanded, ProjectId, RevisionId, SpreadStep, Wants};

use crate::{ServerStoreError, Word};

/// What a team is told of what a deploy changed of one of its spreads, if anything.
pub type WordOfSpread<'a> = &'a (dyn Fn(&SpreadStep) -> Option<Word> + Send + Sync);

/// What a deploy gets as it is handed out, and who has the say since.
///
/// - `hand_memory` judges `wants` by `weft_domain::hand` and writes what that says, in one step with every read it is
///   judged by: where the app is, what is set aside for it there, the move of it that holds room, who has the say, and
///   the asking server's room and whether its agent takes figures, as it said last; and of a production, the same of
///   each spread that starts or serves and its server. It answers what it did (decision 1028): the figure the deploy is
///   handed out with, and which spreads got another or ended, a starting one gone and a serving one leaving; or why it is
///   not handed out, and then nothing is written: also where who has the say or the move does not read back
///   (`NotHanded::Unread`), which the store logs. So of apps that ask at once for a server's last room one gets it, and
///   no placement, booking or spread is judged between the look for room and what is set aside. What `word` says of each
///   spread it changed is written in that step too, in the activity log the same store keeps, all or none
///   (`specs/tla/SpreadEnded.tla`): no later one finds that spread to end, so none could tell of it.
/// - `settle_memory` sets aside for an app the figure of `live`, the deploy of it that the caller found live, where
///   `weft_domain::AppMemory::settled` says so, and for its spreads that start or serve, in one step with every read it
///   is judged by. Whether it changed anything: of callers that take it at once one is told so. It never sets more aside.
/// - `figures_owed` lists the apps of every team that have more set aside, on any of their servers, than the deploy with
///   the say was handed as its own, and no move that holds room, in the order of `says_of`: `settle_memory` changes them
///   once that deploy is live. One read.
/// - `says_of` lists who has the say for the apps of `projects`, by project, then environment by name. An app no deploy
///   has the say over is not in it.
///
/// Placing an app gives nobody the say, and deleting its project forgets who had it. A switch and a failover keep it as
/// `weft_domain::Say::landed` says, in their own step.
pub trait FigureStore: Send + Sync {
    fn hand_memory(
        &self,
        wants: &Wants,
        word: WordOfSpread<'_>,
    ) -> impl Future<Output = Result<Result<Handed, NotHanded>, ServerStoreError>> + Send;

    fn settle_memory(
        &self,
        project: &ProjectId,
        environment: EnvTarget,
        live: &RevisionId,
    ) -> impl Future<Output = Result<bool, ServerStoreError>> + Send;

    fn figures_owed(&self) -> impl Future<Output = Result<Vec<AppSay>, ServerStoreError>> + Send;

    fn says_of(
        &self,
        projects: &[ProjectId],
    ) -> impl Future<Output = Result<Vec<AppSay>, ServerStoreError>> + Send;
}
