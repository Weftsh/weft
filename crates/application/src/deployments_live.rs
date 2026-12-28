//! A build of production that finished goes live by itself, or waits for a person (`specs/tla/Deploys.tla`, and `Ends` in
//! `specs/tla/ProjectStop.tla`).

use weft_domain::{ProductionAlias, Revision, RevisionId, RevisionStatus};
use weft_ports::{Clock, DeploymentStore, DeploymentStoreError, Ids};

use crate::deployments::{ATTEMPTS, DeployError, Deployments, production_ready, ready_in_production};

impl<S: DeploymentStore, I: Ids + ?Sized, C: Clock + ?Sized> Deployments<'_, S, I, C> {
    /// A production build that finished ready goes live if it was deployed after the revision production
    /// serves and production was not rolled back (decision 0040). "After" is judged against the alias read
    /// in the same compare-and-set, in the order the store keeps deploys (`specs/tla/Deploys.tla`'s
    /// `must-fail-stale` judges it against an earlier read, and an older build replaces a newer one). Production's
    /// as it was deployed, whatever the project's branch is now (decision 0065); any other does nothing, nor does one
    /// that is gone, looked at with the alias or after it (`DeploymentStore::history`). Answers how many of production's
    /// deployments stood ready then; none for a deployment that is not judged.
    ///
    /// Nor does one whose project was stopped since it was asked for, which the write itself compares: it stays ready with
    /// why among its warnings, for a person to promote.
    pub(crate) async fn go_live_if_newest(&self, built: &mut Revision) -> Result<Option<usize>, DeployError> {
        if !production_ready(built) {
            return Ok(None);
        }
        for _ in 0..ATTEMPTS {
            let (project, revision) = (&built.project, &built.id);
            // Newest first: `revision` was deployed after what production serves if it comes before that, or if the store
            // no longer has that one, which is older than anything it has.
            let (stood, made) = self.store.history(project).await?;
            let mut alias = stood.clone();
            let (read, ready) = (alias.version(), Some(ready_in_production(&made)));
            if !made.iter().any(|r| &r.id == revision && !r.gone(&alias)) {
                return Ok(ready);
            }
            let newer = made.iter().take_while(|r| !alias.ends_newer(&r.id)).any(|r| &r.id == revision);
            if !alias.promote_finished(revision, RevisionStatus::Ready, newer, read)? {
                return Ok(ready);
            }
            let why = match self.store.put_live(built, &alias, read).await {
                Ok(Ok(())) => return Ok(ready),
                Ok(Err(why)) => why,
                Err(DeploymentStoreError::Conflict) => continue,
                Err(other) => return Err(other.into()),
            };
            let mut waits = built.clone();
            waits.warnings.push(why.to_string());
            match self.store.pass_over(&waits, &passing_over_too(stood, &waits.id, &made), read).await {
                Ok(()) => {
                    *built = waits;
                    return Ok(ready);
                }
                Err(DeploymentStoreError::Conflict) => {}
                Err(other) => return Err(other.into()),
            }
        }
        Err(DeployError::Busy)
    }
}

/// `alias`, which passes over `build` beside those it did, all of them the newest first as in `made`.
fn passing_over_too(mut alias: ProductionAlias, build: &RevisionId, made: &[Revision]) -> ProductionAlias {
    let older = |other: &RevisionId| made.iter().skip_while(|r| &r.id != build).any(|r| &r.id == other);
    let mut passed = alias.passed_over().to_vec();
    let at = passed.iter().position(older).unwrap_or(passed.len());
    passed.insert(at, build.clone());
    alias.move_on();
    alias.passing_over(passed)
}
