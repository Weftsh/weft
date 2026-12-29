//! Deployments on the wire.

use serde::{Deserialize, Serialize};
use weft_domain::{
    BranchLabel, EnvTarget, Project, Revision, RevisionStatus, Timestamp, preview_host, production_host,
};

use crate::TimelineView;

/// What to deploy. Without a branch, the production branch.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(deny_unknown_fields)]
pub struct StartDeploy {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branch: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub commit: Option<String>,
    /// A folder uploaded with `uploads.create`, in place of a commit (decision 0096).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub upload: Option<String>,
    /// Say what the deploy would do, with the same checks, and deploy nothing: the answer is a `DeployPlan`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub dry_run: bool,
}

/// What a deploy would do, the answer to a dry run. Nothing is queued or built.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct DeployPlan {
    pub branch: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub commit: Option<String>,
    /// `production` (the production branch: it goes live when its build is ready) or `preview`.
    pub environment: String,
    /// Where it would serve: production's URL, or the branch's preview URL.
    pub url: String,
    /// The deployment production serves now, which this one would replace; production only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub replaces: Option<String>,
    /// The environment variables its build and app would get, by name: never their values.
    pub variables: Vec<String>,
    /// The server that would build and serve it, when one can now.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub server: Option<String>,
    /// Why it would wait for a server instead, when none can take it now.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub waits: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum DeploymentStatus {
    Building,
    Ready,
    Failed,
    /// Not built: a push the project's own rules turned away (decision 0068).
    Skipped,
}

impl From<RevisionStatus> for DeploymentStatus {
    fn from(status: RevisionStatus) -> Self {
        match status {
            RevisionStatus::Building => Self::Building,
            RevisionStatus::Ready => Self::Ready,
            RevisionStatus::Failed => Self::Failed,
            RevisionStatus::Skipped => Self::Skipped,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct DeploymentView {
    pub id: String,
    pub branch: String,
    /// On production's own build of a preview that was promoted (decision 0248): that preview. It is served at
    /// production's address alone, once it is live.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub promoted_from: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub commit: Option<String>,
    /// The commit's subject line (first line of its message), when known (decision 0199).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub commit_title: Option<String>,
    /// The rest of the commit message after the subject, when there is one (decision 0199).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub commit_body: Option<String>,
    pub status: DeploymentStatus,
    /// Why the build failed, when it did: the command, how it ended, the end of its output.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// What skipped it, when the project's own rules did: `git.deploymentEnabled` or `ignoreCommand`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub skipped: Option<String>,
    /// What its configuration asked for that Weft did not do, one line each.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub warnings: Vec<String>,
    /// What it runs, as its build found it: its site, functions, other processes and crons (decision 0080).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(value_type = Option<crate::schemas::RunningShape>)]
    pub running: Option<weft_domain::Running>,
    /// How its preview answered its smoke test, once its server took one (decision 0084): its screenshot is served at
    /// its URL with the screenshot's path.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(value_type = Option<crate::schemas::SmokeTestShape>)]
    pub smoke: Option<weft_domain::SmokeTest>,
    /// Whether production points at this deployment: its server serves it, or does once it has its build (`moving_over`,
    /// `switching`).
    pub production: bool,
    /// Its build is ready and production is still to move to it, by itself and within moments: read it again to see it
    /// live. Absent on one that waits for a person to promote it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub going_live: bool,
    /// On the deployment production serves: a person rolled back to it, and builds of the production branch
    /// that finish wait until one is promoted (decision 0040).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub rolled_back: bool,
    /// Production's settings are what holds it, so `memory_production` counts for it; where this is absent,
    /// `memory_previews` does. `production` says another thing: which deployment production points at. After a rollback
    /// the newest build of the production branch is production's no more (`production` is false), and is held to
    /// production's memory still, as it was made as production.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub runs_as_production: bool,
    /// The branch's preview URL, `https://<branch>--<project>-<scope>.<previews domain>`, such as
    /// `https://main--shop-r7yy2576.preview.example.com`; production's URL when `production` is true: its verified
    /// custom domain when the project has one, else `https://<project>-<scope>.<platform domain>`.
    pub url: String,
    pub created_at: u64,
    /// When its preview was removed (decision 0258): `status` is as it was, and `url` leads to it no more unless
    /// `production` is true.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub removed_at: Option<u64>,
    /// Who removed it, as the team's activity names them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub removed_by: Option<String>,
    /// In the list of deployments, on the one its branch's address serves: when its preview goes, as the branch was
    /// deleted on GitHub (decision 0258). A push of the branch before then keeps it. Absent on what production serves.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub goes_at: Option<u64>,
    /// On a build nobody has begun, why it waits: no server has the room, or takes its kind, or is online, or the one
    /// that could take it is at work on another job, and which. A project the caller may not see is `another app`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub waits: Option<String>,
    /// What its app wrote to its server's disk lately, which a move or the next deploy loses (decision 0082): absent
    /// when it wrote nothing, or no server has said in the last ten minutes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(value_type = Option<crate::schemas::DiskWritesShape>)]
    pub disk_writes: Option<weft_domain::DiskWrites>,
    /// What its app is doing, as the server serving it last said (decision 0097): absent when no server serving it
    /// has said in the last three minutes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub app: Option<crate::AppView>,
    /// On production spread across the team's servers (decision 0178): its home first, then each server running its
    /// web processes besides, oldest first. Empty while it runs on its home alone.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub runs_on: Vec<RunsOnView>,
    /// On the deployment production points at, while the server production runs on has no build of it (decision 0222):
    /// what that server goes on serving until it has.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub moving_over: Option<crate::MovingOverView>,
    /// The other servers production runs on, spread across several, that say they have no build of it either, each
    /// as `moving_over` says it of the first.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub also_moving_over: Vec<crate::MovingOverView>,
    /// In the answer to a promote or a rollback: production's server, which has not said yet that it serves this
    /// deployment. It does within seconds where it still has its build, and where it has not, it builds it again first
    /// and serves the one before until then, as `moving_over` says in the list of deployments (decision 0222).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub switching: Option<String>,
    /// A live multi-step timeline of this deploy (decision 0224): coarse from status and waits; fine events later.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timeline: Option<TimelineView>,
}

/// One of the servers a production spread across the team's servers runs on (decision 0178).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct RunsOnView {
    pub server: String,
    /// `home`, the server it is placed on, which builds it and runs its crons, workers and jobs; or, for a spread
    /// running its web processes alone, `starting` (its names do not point at it yet), `serving`, `sending on` (its
    /// names point at it, but it runs none of this deployment yet, so its router sends this deployment's visitors on to
    /// a server running it), `catching up` (it serves the deployment before until it has this one's build, decision
    /// 0036), or `leaving` (its names have left it, and it stops once nothing can still send to it).
    pub runs_as: String,
}

/// The domains URLs are built on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Domains {
    pub platform: String,
    pub previews: String,
}

impl DeploymentView {
    pub fn of(project: &Project, revision: &Revision, production: bool, domains: &Domains) -> Self {
        let status = DeploymentStatus::from(revision.status);
        let (commit_title, commit_body) = match revision.commit_message.as_deref() {
            Some(message) => (
                Some(weft_domain::commit_title(message).to_owned()),
                weft_domain::commit_body(message).map(str::to_owned),
            ),
            None => (None, None),
        };
        let mut view = Self {
            id: revision.id.to_string(),
            branch: revision.branch.clone(),
            promoted_from: revision.promoted_from.as_ref().map(ToString::to_string),
            commit: revision.commit.clone(),
            commit_title,
            commit_body,
            status,
            error: revision.failure.clone().filter(|_| revision.status != RevisionStatus::Skipped),
            skipped: revision.failure.clone().filter(|_| revision.status == RevisionStatus::Skipped),
            warnings: revision.warnings.clone(),
            running: revision.running.clone(),
            smoke: revision.smoke.clone(),
            production,
            going_live: false,
            rolled_back: false,
            runs_as_production: revision
                .runs_as(production.then_some(&revision.id))
                .any(|app| app == EnvTarget::Production),
            url: url_of(project, &revision.branch, production || revision.promoted_from.is_some(), domains),
            created_at: revision.created_at.as_millis(),
            removed_at: revision.removed.as_ref().map(|removed| removed.at.as_millis()),
            removed_by: revision.removed.as_ref().map(|removed| removed.by.clone()),
            goes_at: None,
            waits: None,
            disk_writes: None,
            app: None,
            runs_on: Vec::new(),
            moving_over: None,
            also_moving_over: Vec::new(),
            switching: None,
            timeline: None,
        };
        view.refresh_timeline(revision.created_at);
        view
    }

    /// Rebuilds the coarse timeline from `status` and `waits` (decision 0224).
    ///
    /// Chips stay empty here: the deployment row already shows Production / branch. Terminal runs
    /// without a stored completion time omit `finished_at` (and clear `elapsed`) so the dashboard
    /// never treats list-poll time as the run's end and counts up forever.
    pub fn refresh_timeline(&mut self, now: Timestamp) {
        let started_at = Timestamp::from_millis(self.created_at);
        let building = self.status == DeploymentStatus::Building;
        let failed = self.status == DeploymentStatus::Failed;
        let finished_ok = matches!(self.status, DeploymentStatus::Ready | DeploymentStatus::Skipped);
        let mut timeline = TimelineView::deploy(
            format!("Deploy {}", self.branch),
            Vec::new(),
            building,
            failed,
            finished_ok,
            self.waits.as_deref(),
            started_at,
            now,
        );
        if !building {
            timeline.finished_at = None;
            timeline.elapsed = String::new();
        }
        self.timeline = Some(timeline);
    }
}

/// Where `branch` of `project` serves: production's URL when `production`, else the branch's preview URL. A private
/// project has neither (decision 0167): its networks reach it at `http://<project>.internal`, production from
/// production and a branch's preview from the same branch's previews.
pub fn url_of(project: &Project, branch: &str, production: bool, domains: &Domains) -> String {
    if project.access.private {
        return internal_url(project);
    }
    let scope = weft_domain::project_scope(&project.id);
    let host = if production {
        production_host(&project.name, &scope, &domains.platform)
    } else {
        preview_host(&BranchLabel::from_branch(branch), &project.name, &scope, &domains.previews)
    };
    format!("https://{host}")
}

impl DeploymentView {
    /// Shows the deployment production serves at `domain`, its project's verified custom domain. A preview keeps its
    /// own address, and a private project its networks' (decision 0167).
    pub fn serve_at(&mut self, domain: &str) {
        if self.production && !self.url.starts_with("http://") {
            self.url = format!("https://{domain}");
        }
    }
}

/// Where a private project's networks reach it (decision 0167): `http://shop.internal`.
pub fn internal_url(project: &Project) -> String {
    format!("http://{}{}", project.name, weft_domain::network::INTERNAL_SUFFIX)
}

#[cfg(test)]
#[path = "deployments_tests.rs"]
mod tests;
