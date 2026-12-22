//! What a claim that fails says of the deploys it held back.

use super::*;
use crate::builds::BuildError;

/// The gate holds the first deploy it is asked of back, and cannot be asked of another.
struct Falters;

impl PlanGate for Falters {
    type Turn = ();

    async fn held(&self, app: &BranchApp) -> Result<Option<NeedsPlan>, PlanError> {
        match app.branch.as_str() {
            "main" => Ok(Some(NeedsPlan::FirstAppLive)),
            _ => Err(PlanError::Unavailable("the database went away".to_owned())),
        }
    }

    async fn turn(&self, _: &BranchApp) -> Result<Option<()>, PlanError> {
        Ok(None)
    }

    async fn over(&self, (): ()) {}

    async fn told(&self, _: &BranchApp, _: NeedsPlan) -> Result<(), PlanError> {
        Ok(())
    }
}

/// No later claim says it: the deploy has ended, and its job with it.
#[test]
fn a_claim_that_fails_still_says_what_it_held_back() {
    let team = Team::new();
    let blog = team.world.project("prj_2", "blog");
    let held = team.deploys(&blog, "main");
    team.deploys(&blog, "feature/login");
    let server = ServerId::parse("srv_a").unwrap();
    let claim = team.builds_of(Falters);
    let failed = block_on(claim.claim_for(&server, &team.world.team, true, |_| true)).unwrap_err();
    assert!(matches!(failed.error, BuildError::Deploy(_)), "{failed:?}");
    let refused: Vec<_> = failed.refused.into_iter().map(|revision| (revision.id, revision.status)).collect();
    assert_eq!(refused, [(held, RevisionStatus::Failed)]);
}
