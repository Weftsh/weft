//! What a stop of its project lets a build that finished write (`Ends` in `specs/tla/ProjectStop.tla`; `NoOtherGoesLive`
//! and `OldEnds` rest on it, and `ProjectStopMC.must-fail-unchecked.cfg` is a store that compares nothing). Projects and
//! deployments are two stores, and each has a step of its own that stops a project: its test gives that as `stop(project)`.

use weft_domain::{
    EnvTarget, PassedByStop, ProductionAlias, Project, Revision, RevisionId, RevisionStatus, Stopping,
};
use weft_ports::{DeploymentStore, DeploymentStoreError, ProjectStore};

use crate::deployment_store::{rev, revision};
use crate::project_store::project;

/// A deploy of `shop` that still builds, asked for after `stops` stops: production's, or a preview.
fn building(id: &str, environment: EnvTarget, stops: u64) -> Revision {
    let commit = None;
    Revision { environment, stops, commit, ..revision(id, "prj_1", RevisionStatus::Building, 1) }
}

/// `made` as its build that ended ready says it is.
fn built(made: &Revision) -> Revision {
    Revision {
        status: RevisionStatus::Ready,
        warnings: vec!["vercel.json: regions: ignored".to_owned()],
        commit: Some("a".repeat(40)),
        commit_message: Some("Fix the till".to_owned()),
        ..made.clone()
    }
}

async fn shop(projects: &impl ProjectStore) -> Project {
    let shop = project("prj_1", "team_a", "shop");
    projects.create(shop.clone()).await.unwrap();
    shop
}

async fn kept(deployments: &impl DeploymentStore, id: &RevisionId) -> Revision {
    deployments.revision(&crate::deployment_store::project("prj_1"), id).await.unwrap().unwrap()
}

/// `alias` with production pointed at `build`.
fn at(alias: &ProductionAlias, build: &RevisionId) -> ProductionAlias {
    let mut alias = alias.clone();
    alias.promote(build, RevisionStatus::Ready, alias.version()).unwrap();
    alias
}

fn asked_before(shop: &Project) -> Result<(), PassedByStop> {
    Err(PassedByStop::AskedBefore(shop.name.clone()))
}

fn starts_nothing(shop: &Project) -> Result<(), PassedByStop> {
    Err(PassedByStop::StartsNothing(shop.name.clone()))
}

/// Has `made` made ready and production pointed at it, each of which is to be answered `said`: refused, neither writes.
async fn both(deployments: &impl DeploymentStore, made: &Revision, said: &Result<(), PassedByStop>) {
    let ready = built(made);
    assert_eq!(&deployments.make_ready(&ready).await.unwrap(), said, "{}", made.id);
    assert_eq!(&kept(deployments, &made.id).await, if said.is_ok() { &ready } else { made });
    let before = deployments.alias(&made.project).await.unwrap();
    let after = at(&before, &made.id);
    assert_eq!(&deployments.put_live(&ready, &after, before.version()).await.unwrap(), said, "{}", made.id);
    assert_eq!(deployments.alias(&made.project).await.unwrap(), if said.is_ok() { after } else { before });
}

/// `shop`, with the deployments `made` of it.
async fn shop_with(
    projects: &impl ProjectStore,
    deployments: &impl DeploymentStore,
    made: &[Revision],
) -> Project {
    for one in made {
        deployments.add_revision(one.clone()).await.unwrap();
    }
    shop(projects).await
}

/// Production's and previews alike.
pub async fn writes_of_a_stopped_project_only_the_deploy_that_starts_it(
    projects: &impl ProjectStore,
    deployments: &impl DeploymentStore,
    stop: impl AsyncFn(&Project) -> Stopping,
) {
    let (production, preview) = (EnvTarget::Production, EnvTarget::Preview);
    let made = [
        building("rev_1", production, 0),
        building("rev_2", production, 0),
        building("rev_3", preview, 0),
        building("rev_4", production, 1),
        building("rev_5", preview, 1),
    ];
    let shop = shop_with(projects, deployments, &made).await;
    let [running, old, old_preview, starts, waits] = &made;
    both(deployments, running, &Ok(())).await;

    stop(&shop).await;
    both(deployments, old, &asked_before(&shop)).await;
    both(deployments, old_preview, &asked_before(&shop)).await;
    both(deployments, starts, &starts_nothing(&shop)).await;
    assert!(projects.starts_with(&shop.id, &starts.id, 1, None).await.unwrap());
    both(deployments, waits, &starts_nothing(&shop)).await;
    both(deployments, starts, &Ok(())).await;
}

pub async fn writes_of_a_project_that_runs_again_what_was_asked_for_since_its_last_stop(
    projects: &impl ProjectStore,
    deployments: &impl DeploymentStore,
    stop: impl AsyncFn(&Project) -> Stopping,
) {
    let (production, preview) = (EnvTarget::Production, EnvTarget::Preview);
    let made = [
        building("rev_1", production, 1),
        building("rev_2", preview, 1),
        building("rev_3", production, 2),
        building("rev_4", preview, 2),
    ];
    let shop = shop_with(projects, deployments, &made).await;
    for _ in 0..2 {
        stop(&shop).await;
        assert!(projects.start(&shop.id).await.unwrap());
    }
    let [old, old_preview, newer, newer_preview] = &made;
    both(deployments, old, &asked_before(&shop)).await;
    both(deployments, old_preview, &asked_before(&shop)).await;
    both(deployments, newer, &Ok(())).await;
    both(deployments, newer_preview, &Ok(())).await;
}

/// `rev_1` live and `rev_2` ready as shop is stopped, before production moves to it: the alias as it stands.
async fn stopped_between(
    projects: &impl ProjectStore,
    deployments: &impl DeploymentStore,
    stop: impl AsyncFn(&Project) -> Stopping,
) -> (Project, Revision, ProductionAlias) {
    let made = ["rev_1", "rev_2"].map(|id| building(id, EnvTarget::Production, 0));
    let shop = shop_with(projects, deployments, &made).await;
    for one in &made {
        assert_eq!(deployments.make_ready(&built(one)).await.unwrap(), Ok(()));
    }
    let [live, late] = made.map(|one| built(&one));
    let served = at(&ProductionAlias::default(), &live.id);
    assert_eq!(deployments.put_live(&live, &served, 0).await.unwrap(), Ok(()));
    stop(&shop).await;
    (shop, late, served)
}

/// What a person writes is compared with no stop.
pub async fn leaves_production_where_it_is_when_a_stop_comes_between_the_two_writes(
    projects: &impl ProjectStore,
    deployments: &impl DeploymentStore,
    stop: impl AsyncFn(&Project) -> Stopping,
) {
    let (shop, late, served) = stopped_between(projects, deployments, stop).await;
    let moved = at(&served, &late.id);
    assert_eq!(deployments.put_live(&late, &moved, 1).await.unwrap(), asked_before(&shop));
    assert_eq!(
        (kept(deployments, &late.id).await, deployments.alias(&shop.id).await.unwrap()),
        (late, served)
    );
    deployments.save_alias(&shop.id, &moved, 1).await.unwrap();
    assert_eq!(deployments.alias(&shop.id).await.unwrap(), moved, "a person's");
}

pub async fn passes_over_a_build_and_says_why_or_neither(
    projects: &impl ProjectStore,
    deployments: &impl DeploymentStore,
    stop: impl AsyncFn(&Project) -> Stopping,
) {
    let (shop, late, served) = stopped_between(projects, deployments, stop).await;
    let waits = Revision { warnings: vec!["it was stopped".to_owned()], ..late.clone() };
    let mut over = served.passing_over([late.id.clone()]);
    over.move_on();
    assert_eq!(deployments.pass_over(&waits, &over, 0).await, Err(DeploymentStoreError::Conflict));
    assert_eq!(kept(deployments, &late.id).await, late);
    deployments.pass_over(&waits, &over, 1).await.unwrap();
    assert_eq!(
        (kept(deployments, &late.id).await, deployments.alias(&shop.id).await.unwrap()),
        (waits, over)
    );
}

/// Beside the stop, `put_live` is `save_alias`: only over the alias that was read.
pub async fn goes_live_only_over_the_alias_that_was_read(
    projects: &impl ProjectStore,
    deployments: &impl DeploymentStore,
    _: impl AsyncFn(&Project) -> Stopping,
) {
    let shop = shop(projects).await;
    let ready = built(&building("rev_1", EnvTarget::Production, 0));
    deployments.add_revision(ready.clone()).await.unwrap();
    let first = at(&ProductionAlias::default(), &ready.id);
    let conflict = Err(DeploymentStoreError::Conflict);
    assert_eq!(deployments.put_live(&ready, &first, 3).await, conflict, "there is none yet");
    assert_eq!(deployments.put_live(&ready, &first, 0).await, Ok(Ok(())));
    assert_eq!(deployments.put_live(&ready, &at(&first, &rev("rev_0")), 0).await, conflict);
    assert_eq!(deployments.alias(&shop.id).await.unwrap(), first);

    let mut noted = first.passing_over([rev("rev_9")]);
    noted.move_on();
    assert_eq!(deployments.put_live(&ready, &noted, 1).await, Ok(Ok(())));
    assert_eq!(deployments.alias(&shop.id).await.unwrap(), noted, "it comes back whole");
}

/// Its project was deleted as it was built, or it is of none.
pub async fn knows_no_deployment_of_a_project_that_is_gone(
    projects: &impl ProjectStore,
    deployments: &impl DeploymentStore,
    _: impl AsyncFn(&Project) -> Stopping,
) {
    let alias = ProductionAlias::default();
    let ready = built(&building("rev_1", EnvTarget::Production, 0));
    let unknown = DeploymentStoreError::UnknownRevision(ready.id.clone());
    assert_eq!(deployments.make_ready(&ready).await, Err(unknown.clone()));
    assert_eq!(deployments.put_live(&ready, &at(&alias, &ready.id), 0).await, Err(unknown.clone()));
    assert_eq!(deployments.pass_over(&ready, &alias, 0).await, Err(unknown.clone()));
    shop(projects).await;
    assert_eq!(deployments.make_ready(&ready).await, Err(unknown), "the project has no such deployment");
    assert_eq!(deployments.alias(&ready.project).await.unwrap(), alias);
}
