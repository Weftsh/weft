//! Which of a team's apps are live, as its plan counts them (decision 0087), and what the plan says of a deploy while
//! what one project's production serves does not read back, as a row a later release wrote does not to this one.

use std::slice::from_ref;

use weft_domain::billing::may_go_on;
use weft_domain::{BranchApp, NeedsPlan, PlanStanding, Project, RevisionStatus};
use weft_ports::DeploymentStore;

use crate::billing::{PlanError, unavailable};
use crate::deployments::alias_beside;

/// The apps whose deploys do not go on now, as `PlanGate::held_among` says them: why the plan holds them back, or None
/// where whether it does hangs on what does not read back.
pub type Held = Vec<(BranchApp, Option<NeedsPlan>)>;

/// Each branch, production's or a preview, with a deployment that was built and so is served. A project that is deleted
/// has none, and a deployment that was removed is served only as production.
#[derive(Debug, Default)]
pub(crate) struct LiveApps {
    sure: Vec<BranchApp>,
    /// Those with only removed deployments, of projects whose alias does not read back: each is live if production
    /// serves one of them.
    unread: Vec<BranchApp>,
}

impl LiveApps {
    /// Those of `projects`.
    pub(crate) async fn of(store: &impl DeploymentStore, projects: &[Project]) -> Result<Self, PlanError> {
        let mut live = Self::default();
        for project in projects {
            let revisions = store.revisions(&project.id).await.map_err(unavailable)?;
            let alias = match revisions.iter().find(|r| r.removed.is_some()) {
                Some(removed) => alias_beside(store, &project.id, &removed.id).await.map_err(unavailable)?,
                None => Some(Default::default()),
            };
            for built in revisions.into_iter().filter(|r| r.status == RevisionStatus::Ready) {
                let apps = match &alias {
                    _ if built.removed.is_none() => &mut live.sure,
                    Some(alias) if alias.current() == Some(&built.id) => &mut live.sure,
                    Some(_) => continue,
                    None => &mut live.unread,
                };
                let app = BranchApp { project: built.project, branch: built.branch };
                if !apps.contains(&app) {
                    apps.push(app);
                }
            }
        }
        Ok(live)
    }

    /// All of them: it fails where that is not known.
    pub(crate) fn known(self) -> Result<Vec<BranchApp>, PlanError> {
        match self.unread.first() {
            Some(app) => {
                Err(unavailable(format!("the row of {} in `aliases` does not read back", app.project)))
            }
            None => Ok(self.sure),
        }
    }

    /// Those of `apps` a deploy of which does not go on now (`may_go_on`). Where that would be otherwise with one more app
    /// live, of those that do not read back, it hangs on them.
    pub(crate) fn held<'a>(&self, standing: PlanStanding, apps: impl Iterator<Item = &'a BranchApp>) -> Held {
        let mut held = Held::new();
        for app in apps {
            let said = may_go_on(standing, &self.sure, app);
            let with = |one: &BranchApp| may_go_on(standing, &[&self.sure, from_ref(one)].concat(), app);
            if self.unread.iter().any(|one| with(one) != said) {
                held.push((app.clone(), None));
            } else if let Err(why) = said {
                held.push((app.clone(), Some(why)));
            }
        }
        held
    }
}

/// Whether the plan holds a deploy of `app` back is not known now: it is neither put live nor ended.
pub(crate) fn in_doubt(app: &BranchApp) -> PlanError {
    let BranchApp { project, branch } = app;
    unavailable(format!(
        "whether {branch} of {project} may go live hangs on a row of `aliases` that does not read back"
    ))
}
