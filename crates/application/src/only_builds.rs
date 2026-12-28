//! No move is booked for an app that has its only build on the server it would leave (decision 0071,
//! `BooksWhatCanGo` in `specs/tla/UnroutedMoves.tla`): it was deployed from a folder, and the team's bucket does not hold
//! the build. With no bucket no other server can ever get it. With one, an agent sends a build made before it was connected
//! there on its own, a minute or more later, or never (one too large to keep), so each booking asks the bucket for the very
//! build. A drain asks it of every app on the server before it moves any, and of each as its turn comes; the autoscaler's
//! moves ask it of theirs. The autoscaler also looks at the apps of every team without a bucket at once, as each pass
//! begins, and chooses none of them (`specs/tla/Autoscaler.tla`); that look asks no bucket.

use std::collections::BTreeSet;
use std::fmt::Debug;
use std::pin::Pin;

use weft_domain::kept::KeptObject;

use weft_domain::{
    EnvTarget, MoveCause, Placement, Project, ProjectId, Revision, ServerId, only_build_here, routed_as,
};
use weft_ports::{
    ActivityStore, Clock, DeploymentStore, DeploymentStoreError, DomainStore, Ids, MoveStore, ProjectStore,
    ServerStore, SpreadStore, TellsOfMoves, TellsOfServers,
};

use crate::cloud_errors::listed;
use crate::deployments::routed_if_known;
use crate::moving::{MoveError, Moving};
use crate::moving_target::Next;

/// Apps with their only build on the server they run on.
pub(crate) type OnlyBuilds = BTreeSet<(ProjectId, EnvTarget)>;

/// What a team's bucket says of a build, or of every build of an app that needs it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InBucket {
    /// Any of the team's servers can take it from there.
    Held,
    /// The team has a bucket, and the build is not in it: its server may send it yet, or never does.
    NotYet,
    NoBucket,
    /// The bucket, or whether there is one, cannot be asked now. Never one of the others: that would end a drain.
    Unknown,
    /// Which builds the app needs is not known, as what its production serves does not read back. No bucket says this.
    AppUnread,
}

/// What a `KeptBuilds` says, in time.
pub type Says<'a> = Pin<Box<dyn Future<Output = Vec<InBucket>> + Send + 'a>>;

/// A team's bucket, asked only where an app hangs on it.
pub trait KeptBuilds: Debug + Send + Sync {
    /// Whether it holds each of `builds`, in their order. All that one decision hangs on is asked for at once, so that a
    /// bucket may be asked for many side by side. Whether one is sealed is the agent's to check, as it takes it.
    fn hold<'a>(&'a self, builds: &'a [KeptObject]) -> Says<'a>;
}

/// The same answer for every build: where none is asked for, or the bucket is not what matters.
impl KeptBuilds for InBucket {
    fn hold<'a>(&'a self, builds: &'a [KeptObject]) -> Says<'a> {
        Box::pin(std::future::ready(vec![*self; builds.len()]))
    }
}

/// Where a team's builds are kept, which every booking of a move asks.
#[derive(Debug)]
pub struct BuildsKept<'a, R: ?Sized> {
    pub deployments: &'a R,
    pub bucket: &'a dyn KeptBuilds,
}

impl<R: DeploymentStore + ?Sized> BuildsKept<'_, R> {
    /// Whether another server can get what is routed of the app: `Held` where the bucket holds each build it needs, one
    /// that came from a commit needing none, and otherwise what is said of the first that it does not. `AppUnread` where
    /// what is routed cannot be told, which fails nothing for the other apps.
    pub(crate) async fn elsewhere(&self, project: &ProjectId, app: EnvTarget) -> Result<InBucket, MoveError> {
        let said = self.each_elsewhere(&[(project, app)]).await?;
        Ok(said.first().copied().unwrap_or(InBucket::Unknown))
    }

    /// `elsewhere` of each of `apps`, in their order, the bucket asked once for them all.
    pub(crate) async fn each_elsewhere(
        &self,
        apps: &[(&ProjectId, EnvTarget)],
    ) -> Result<Vec<InBucket>, MoveError> {
        let mut needed = Vec::with_capacity(apps.len());
        for (project, app) in apps {
            let revisions = self.deployments.revisions(project).await?;
            let routed = routed_if_known(self.deployments, project, *app, &revisions).await?;
            needed.push(routed.map(|routed| from_folders(project, &routed)));
        }
        Ok(each_held(self.bucket, &needed).await)
    }
}

/// The builds another server needs from the bucket to run what is `routed` of an app of `project`.
fn from_folders(project: &ProjectId, routed: &[&Revision]) -> Vec<KeptObject> {
    let folders = routed.iter().filter(|revision| revision.commit.is_none());
    folders.map(|r| KeptObject::Build { project: project.clone(), revision: r.id.clone() }).collect()
}

/// `BuildsKept::elsewhere`, of what is `routed` of an app of `project`.
pub(crate) async fn all_held(bucket: &dyn KeptBuilds, project: &ProjectId, routed: &[&Revision]) -> InBucket {
    let said = each_held(bucket, &[Some(from_folders(project, routed))]).await;
    said.first().copied().unwrap_or(InBucket::Unknown)
}

/// Of the builds each app needs, where that is known: `Held`, or what `bucket` says of the first of them that it does not
/// hold.
async fn each_held(bucket: &dyn KeptBuilds, needed: &[Option<Vec<KeptObject>>]) -> Vec<InBucket> {
    let builds: Vec<KeptObject> = needed.iter().flatten().flatten().cloned().collect();
    let said = if builds.is_empty() { Vec::new() } else { bucket.hold(&builds).await };
    // One it said nothing of is one it was not asked for.
    let mut said = said.into_iter().chain(std::iter::repeat(InBucket::Unknown));
    let of_app = |builds: &Option<Vec<KeptObject>>| {
        let Some(builds) = builds else { return InBucket::AppUnread };
        let these = said.by_ref().take(builds.len());
        these.fold(InBucket::Held, |app, build| if app == InBucket::Held { build } else { app })
    };
    needed.iter().map(of_app).collect()
}

/// Those of `projects`' apps in `placements` that no other server can get the build of, as far as whether their team has a
/// `bucket` tells, or may be so where that could not be read (`None`): what a look chooses none of. Their deployments are
/// read once for them all, no other team's are, and with a bucket none. No move is booked on this alone.
pub(crate) async fn only_builds<'p, R: DeploymentStore + ?Sized>(
    deployments: &R,
    bucket: Option<bool>,
    projects: impl IntoIterator<Item = &'p Project>,
    placements: &[Placement],
) -> Result<OnlyBuilds, DeploymentStoreError> {
    let placed: BTreeSet<&ProjectId> = placements.iter().map(|p| &p.project).collect();
    let ids = projects.into_iter().map(|p| &p.id).filter(|id| placed.contains(id));
    let ids: Vec<ProjectId> = ids.cloned().collect();
    if bucket == Some(true) || ids.is_empty() {
        return Ok(BTreeSet::new());
    }
    let routed = deployments.routed(&ids).await?;
    let standing = deployments.standing(&ids).await?;
    let mut only_here = BTreeSet::new();
    for (stands, newest) in standing.into_iter().zip(routed) {
        let production = stands.production.as_ref().map(|r| r.id.clone());
        // What production serves may be older than its branch's newest, which is all `routed` has.
        let revisions: Vec<_> = newest.ready.into_iter().chain(stands.production).collect();
        for app in [EnvTarget::Production, EnvTarget::Preview] {
            let routed = routed_as(app, production.as_ref(), &revisions);
            if only_build_here(bucket, &routed) != Some(false) {
                only_here.insert((stands.project.clone(), app));
            }
        }
    }
    Ok(only_here)
}

impl<S, P, A, D, I, C> Moving<'_, S, P, A, D, I, C>
where
    S: ServerStore + MoveStore + SpreadStore + TellsOfMoves<A> + TellsOfServers<A> + ?Sized,
    P: ProjectStore + ?Sized,
    A: ActivityStore + ?Sized,
    D: DomainStore + ?Sized,
    I: Ids + ?Sized,
    C: Clock + ?Sized,
{
    /// `target_for_next`, refused while that app has its only build on `from`.
    pub(crate) async fn next_that_can_go<R: DeploymentStore + ?Sized>(
        &self,
        from: &ServerId,
        cause: MoveCause,
        builds: &BuildsKept<'_, R>,
    ) -> Result<Option<Next>, MoveError> {
        let target = self.target_for_next(from, cause).await?;
        self.all_can_go(from, target.iter().map(|next| &next.app), builds).await?;
        Ok(target)
    }

    /// Refuses when any of `apps`, placed on `from`, has its only build there, naming each, or when that cannot be told.
    pub(crate) async fn all_can_go<'p, R: DeploymentStore + ?Sized>(
        &self,
        from: &ServerId,
        apps: impl Iterator<Item = &'p Placement>,
        builds: &BuildsKept<'_, R>,
    ) -> Result<(), MoveError> {
        let apps: Vec<_> = apps.map(|app| (&app.project, app.environment)).collect();
        let said = builds.each_elsewhere(&apps).await?;
        let (mut only_here, mut not_yet) = (Vec::new(), Vec::new());
        for ((project, environment), said) in apps.into_iter().zip(said) {
            let stay = match said {
                InBucket::Held => continue,
                InBucket::NoBucket => &mut only_here,
                InBucket::NotYet => &mut not_yet,
                InBucket::Unknown => return Err(MoveError::BucketUnread),
                InBucket::AppUnread => {
                    return Err(MoveError::ProductionUnread(self.app(project, environment).await?));
                }
            };
            stay.push(self.app(project, environment).await?);
        }
        let server = from.to_string();
        if !only_here.is_empty() {
            return Err(MoveError::OnlyBuildsHere { server, apps: only_here });
        }
        if !not_yet.is_empty() {
            return Err(MoveError::BuildsNotInBucket { server, apps: not_yet });
        }
        Ok(())
    }
}

/// What a person reads of `apps`, each with its only build on `server`, and what to do about it.
pub(crate) fn only_builds_here(server: &str, apps: &[String]) -> String {
    let (builds, was, it, its_repository) = match apps {
        [_] => ("build", "was", "it", "it from its repository"),
        _ => ("builds", "were", "them", "them from their repositories"),
    };
    format!(
        "no other server can get the {builds} of {}, which {was} deployed from a folder (connect a bucket with `weft \
         storage connect` and deploy {it} again, or deploy {its_repository}): {server} keeps its apps",
        listed(apps)
    )
}

/// The same of `apps` whose builds the team's bucket does not hold yet.
pub(crate) fn not_in_the_bucket(server: &str, apps: &[String]) -> String {
    let (build, was, is, it) = match apps {
        [_] => ("build", "was", "is", "it"),
        _ => ("builds", "were", "are", "them"),
    };
    format!(
        "the {build} of {}, which {was} deployed from a folder, {is} not in the team's bucket yet, so no other server can \
         get {it}: {server} keeps its apps (try again in a few minutes, or deploy {it} again)",
        listed(apps)
    )
}
