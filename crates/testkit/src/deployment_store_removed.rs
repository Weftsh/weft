//! The `DeploymentStore` contract for removing a branch's deployments (decision 0258), which holds a store to `Remove`
//! and `Routed` of `specs/tla/PreviewRemoval.tla`: `weft_testkit::removed_deployments_contract!((store, guard))`. The
//! model's names for what goes wrong are in quotes.

use weft_domain::{
    EnvTarget, OurDomains, ProductionAlias, ProjectSlug, Removed, Revision, RevisionId, RevisionStatus,
    Timestamp, app_names, routed_as,
};
use weft_ports::{DeploymentStore, DeploymentStoreError};

use crate::deployment_store::{project, rev, revision};

/// The branch whose deployments are removed, but where a case says otherwise.
const BRANCH: &str = "feature/login";

fn at(millis: u64, by: &str) -> Removed {
    Removed { at: Timestamp::from_millis(millis), by: by.to_owned() }
}

fn preview(id: &str, project: &str, status: RevisionStatus) -> Revision {
    Revision {
        branch: BRANCH.to_owned(),
        environment: EnvTarget::Preview,
        ..revision(id, project, status, 1)
    }
}

async fn made(store: &impl DeploymentStore, all: impl IntoIterator<Item = Revision>) {
    for revision in all {
        store.add_revision(revision).await.unwrap();
    }
}

async fn removes(
    store: &impl DeploymentStore,
    newest: Option<&str>,
    removed: Removed,
) -> Result<Vec<String>, DeploymentStoreError> {
    let marked = store.remove_branch(&project("prj_a"), BRANCH, newest.map(rev).as_ref(), removed).await?;
    Ok(marked.iter().map(ToString::to_string).collect())
}

/// Which of `of`'s deployments are removed, newest first, with when and by whom.
async fn removed_of(store: &impl DeploymentStore, of: &str) -> Vec<(String, Removed)> {
    let all = store.revisions(&project(of)).await.unwrap();
    all.into_iter().filter_map(|r| Some((r.id.to_string(), r.removed?))).collect()
}

/// Production of `of` is pointed at each of `ids` in turn.
async fn promoted(store: &impl DeploymentStore, of: &str, ids: &[&str]) -> ProductionAlias {
    let mut alias = store.alias(&project(of)).await.unwrap();
    let read = alias.version();
    for id in ids {
        alias.promote(&rev(id), RevisionStatus::Ready, alias.version()).unwrap();
    }
    store.save_alias(&project(of), &alias, read).await.unwrap();
    alias
}

/// The addresses `of` answers at, each with the deployment it serves; each is an app of the routing tables too.
async fn addresses(store: &impl DeploymentStore, of: &str) -> Vec<(String, String)> {
    let routed = store.routed(&[project(of)]).await.unwrap().remove(0);
    let (all, ours) =
        (store.revisions(&project(of)).await.unwrap(), OurDomains { platform: "app", previews: "pre" });
    let names = |revisions: &[Revision]| {
        let name = ProjectSlug::parse("shop").unwrap();
        app_names(&name, &project(of), routed.production.as_ref(), revisions, ours)
    };
    // The router's table is made of what is routed, DNS and moves of every deployment: they name the same.
    let served = names(&routed.ready);
    assert_eq!(served, names(&all));
    let apps = [EnvTarget::Production, EnvTarget::Preview];
    let seen: Vec<RevisionId> = apps
        .iter()
        .flat_map(|app| routed_as(*app, routed.production.as_ref(), &all))
        .map(|r| r.id.clone())
        .collect();
    assert!(served.iter().all(|name| seen.contains(&name.revision)), "{served:?}, but {seen:?}");
    let scope = weft_domain::project_scope(&project(of));
    let label = |host: &str| host.replace(&format!("-{scope}"), "");
    served.iter().map(|name| (label(&name.host), name.revision.to_string())).collect()
}

fn served(pairs: &[(&str, &str)]) -> Vec<(String, String)> {
    pairs.iter().map(|(host, id)| ((*host).to_owned(), (*id).to_owned())).collect()
}

/// Whatever its status, and made as production's or as a preview: what a branch deployed while it was the production
/// branch goes with it.
pub async fn removes_every_deployment_of_a_branch_in_one_step(store: &impl DeploymentStore) {
    use RevisionStatus::{Building, Failed, Ready, Skipped};
    let as_production = Revision { environment: EnvTarget::Production, ..preview("rev_1", "prj_a", Ready) };
    let building = preview("rev_5", "prj_a", Building);
    let previews = [("rev_2", Ready), ("rev_3", Failed), ("rev_4", Skipped)];
    made(store, [as_production.clone()]).await;
    made(store, previews.map(|(id, status)| preview(id, "prj_a", status))).await;
    made(store, [building, revision("rev_6", "prj_a", Ready, 6), preview("rev_7", "prj_b", Ready)]).await;
    assert_eq!(removed_of(store, "prj_a").await, [], "nothing is removed as it is made");

    let marked = removes(store, None, at(9, "ada")).await.unwrap();
    assert_eq!(marked, ["rev_5", "rev_4", "rev_3", "rev_2", "rev_1"], "newest first");
    let with_who = marked.into_iter().map(|id| (id, at(9, "ada"))).collect::<Vec<_>>();
    assert_eq!(removed_of(store, "prj_a").await, with_who, "another branch's stays");
    assert_eq!(removed_of(store, "prj_b").await, [], "and another project's of the same branch");
    assert_eq!(store.alias(&project("prj_b")).await.unwrap(), ProductionAlias::default());
    let read = store.revision(&project("prj_a"), &rev("rev_1")).await.unwrap().unwrap();
    assert_eq!(read, Revision { removed: Some(at(9, "ada")), ..as_production }, "all else is as it was");
}

pub async fn says_which_of_the_revisions_named_were_removed(store: &impl DeploymentStore) {
    let ready = RevisionStatus::Ready;
    made(store, ["rev_1", "rev_2"].map(|id| preview(id, "prj_a", ready))).await;
    made(store, [revision("rev_3", "prj_a", ready, 1), preview("rev_4", "prj_b", ready)]).await;
    removes(store, None, at(9, "ada")).await.unwrap();
    made(store, [preview("rev_5", "prj_a", ready)]).await;
    store.remove_branch(&project("prj_b"), BRANCH, None, at(9, "ada")).await.unwrap();
    let removed = async |of: &[&str], named: &[&str]| {
        let projects: Vec<_> = of.iter().map(|id| project(id)).collect();
        let named = named.iter().map(|id| rev(id)).collect();
        let found = store.removed(&projects, &named).await.unwrap();
        found.iter().map(ToString::to_string).collect::<Vec<_>>()
    };
    let named = ["rev_1", "rev_3", "rev_4", "rev_5", "rev_9"];
    assert_eq!(removed(&["prj_a"], &named).await, ["rev_1"], "of the projects asked for, and those named");
    assert_eq!(removed(&["prj_a", "prj_b"], &named).await, ["rev_1", "rev_4"]);
    assert!(removed(&["prj_a"], &[]).await.is_empty());
}

/// `Gone`, and "hasty": one production serves or can go back to is not, though it was removed.
pub async fn says_which_of_the_revisions_named_are_gone(store: &impl DeploymentStore) {
    let ready = RevisionStatus::Ready;
    made(store, ["rev_1", "rev_2", "rev_3"].map(|id| preview(id, "prj_a", ready))).await;
    made(store, [revision("rev_4", "prj_a", ready, 1), preview("rev_5", "prj_b", ready)]).await;
    let gone = async |named: &[(&str, &str)]| {
        let named = named.iter().map(|(of, id)| (project(of), rev(id))).collect();
        let found = store.gone(&named).await.unwrap();
        found.iter().map(|(of, id)| format!("{of}/{id}")).collect::<Vec<_>>()
    };
    let all = ["rev_1", "rev_2", "rev_3", "rev_4", "rev_9"].map(|id| ("prj_a", id));
    assert!(gone(&all).await.is_empty(), "nothing was removed");
    promoted(store, "prj_a", &["rev_1", "rev_2"]).await;
    removes(store, None, at(9, "ada")).await.unwrap();
    assert_eq!(gone(&all).await, ["prj_a/rev_3"], "production serves rev_2 and can go back to rev_1");
    // One nobody promoted anything of has no alias yet.
    store.remove_branch(&project("prj_b"), BRANCH, None, at(9, "ada")).await.unwrap();
    assert_eq!(gone(&[("prj_a", "rev_3"), ("prj_b", "rev_5")]).await, ["prj_a/rev_3", "prj_b/rev_5"]);
    assert!(gone(&[("prj_a", "rev_5"), ("prj_b", "rev_3")]).await.is_empty(), "each of its own project");
    assert!(gone(&[]).await.is_empty());
    let mut alias = store.alias(&project("prj_a")).await.unwrap();
    let read = alias.version();
    alias.rollback(read).unwrap();
    store.save_alias(&project("prj_a"), &alias, read).await.unwrap();
    assert_eq!(gone(&all).await, ["prj_a/rev_2", "prj_a/rev_3"], "production let go of rev_2");
}

/// Its status is its own, and its name stays away.
pub async fn keeps_a_deployment_removed_whose_build_ends_later(store: &impl DeploymentStore) {
    made(store, [preview("rev_1", "prj_a", RevisionStatus::Building)]).await;
    assert_eq!(removes(store, None, at(9, "ada")).await.unwrap(), ["rev_1"]);
    let (shop, id) = (project("prj_a"), rev("rev_1"));
    store.set_status(&shop, &id, RevisionStatus::Ready, None, Vec::new(), None, None).await.unwrap();
    let ended = store.revision(&shop, &id).await.unwrap().unwrap();
    assert_eq!((ended.status, ended.removed), (RevisionStatus::Ready, Some(at(9, "ada"))));
    assert_eq!(addresses(store, "prj_a").await, []);
}

/// "marked": production's build of a promoted preview has the preview's branch and is production's, told by what it was
/// promoted from and not by its environment.
pub async fn never_removes_productions_build_of_a_promoted_preview(store: &impl DeploymentStore) {
    let build = |id, status| Revision {
        environment: EnvTarget::Production,
        promoted_from: Some(rev("rev_1")),
        ..preview(id, "prj_a", status)
    };
    made(store, [preview("rev_1", "prj_a", RevisionStatus::Ready)]).await;
    made(store, [build("rev_2", RevisionStatus::Ready), build("rev_3", RevisionStatus::Building)]).await;
    assert_eq!(removes(store, Some("rev_3"), at(9, "ada")).await.unwrap(), ["rev_1"]);
    assert_eq!(removed_of(store, "prj_a").await, [("rev_1".to_owned(), at(9, "ada"))]);
}

/// "by-name": nobody meant one made after the newest there was when it was asked for.
pub async fn removes_only_up_to_the_newest_that_is_named(store: &impl DeploymentStore) {
    let ready = |id| preview(id, "prj_a", RevisionStatus::Ready);
    made(store, ["rev_1", "rev_2", "rev_3"].map(ready)).await;
    assert_eq!(removes(store, Some("rev_2"), at(9, "github")).await.unwrap(), ["rev_2", "rev_1"]);
    assert_eq!(addresses(store, "prj_a").await, served(&[("feature-login--shop.pre", "rev_3")]));
}

pub async fn refuses_a_newest_that_is_not_the_branchs(store: &impl DeploymentStore) {
    let ready = RevisionStatus::Ready;
    made(store, [preview("rev_1", "prj_a", ready), preview("rev_3", "prj_b", ready)]).await;
    made(store, [revision("rev_2", "prj_a", ready, 2)]).await;
    let before = promoted(store, "prj_a", &["rev_2"]).await;
    for named in ["rev_2", "rev_3", "rev_9"] {
        let refused = removes(store, Some(named), at(9, "ada")).await;
        assert_eq!(refused, Err(DeploymentStoreError::UnknownRevision(rev(named))));
    }
    assert_eq!(removed_of(store, "prj_a").await, []);
    assert_eq!(removed_of(store, "prj_b").await, []);
    assert_eq!(store.alias(&project("prj_a")).await.unwrap(), before);
}

pub async fn marks_nothing_more_when_asked_again(store: &impl DeploymentStore) {
    assert_eq!(removes(store, None, at(8, "ada")).await.unwrap(), [""; 0], "a branch never deployed");
    let ready = |id| preview(id, "prj_a", RevisionStatus::Ready);
    made(store, [ready("rev_1")]).await;
    assert_eq!(removes(store, None, at(9, "ada")).await.unwrap(), ["rev_1"]);
    for newest in [None, Some("rev_1")] {
        assert_eq!(removes(store, newest, at(10, "github")).await.unwrap(), [""; 0]);
    }
    let first = ("rev_1".to_owned(), at(9, "ada"));
    assert_eq!(
        removed_of(store, "prj_a").await,
        std::slice::from_ref(&first),
        "the first time and name stay"
    );
    made(store, [ready("rev_2")]).await;
    assert_eq!(removes(store, None, at(11, "github")).await.unwrap(), ["rev_2"], "one made since");
    assert_eq!(removed_of(store, "prj_a").await, [("rev_2".to_owned(), at(11, "github")), first]);
}

/// "unnoticed": a promote that read the alias before it reads the deployment again, which is removed by now.
pub async fn sends_a_promote_that_read_before_a_removal_back(store: &impl DeploymentStore) {
    let ready = |id, of| preview(id, of, RevisionStatus::Ready);
    made(store, ["rev_1", "rev_2", "rev_3"].map(|id| ready(id, "prj_a"))).await;
    let shop = project("prj_a");
    // A project that never promoted: as empty as before, and it keeps as many to roll back to.
    let read = store.alias(&shop).await.unwrap();
    assert_eq!(removes(store, Some("rev_1"), at(8, "ada")).await.unwrap(), ["rev_1"]);
    let empty = store.alias(&shop).await.unwrap();
    assert!(empty.version() > read.version());
    let untouched = ProductionAlias::default();
    let as_before = ProductionAlias::from_parts(None, Vec::new(), untouched.keep(), empty.version(), false);
    assert_eq!(empty, as_before);
    let mut late = read.clone();
    late.promote(&rev("rev_1"), RevisionStatus::Ready, read.version()).unwrap();
    assert_eq!(store.save_alias(&shop, &late, read.version()).await, Err(DeploymentStoreError::Conflict));

    // One that did: what it serves, can go back to and passed over stay.
    let alias = promoted(store, "prj_a", &["rev_1", "rev_2"]).await.passing_over([rev("rev_3")]);
    store.save_alias(&shop, &alias, alias.version()).await.unwrap();
    assert_eq!(removes(store, None, at(9, "ada")).await.unwrap(), ["rev_3", "rev_2"]);
    let after = store.alias(&shop).await.unwrap();
    assert!(after.version() > alias.version());
    let kept = ProductionAlias::from_parts(
        alias.current().cloned(),
        alias.previous().to_vec(),
        alias.keep(),
        after.version(),
        alias.rolled_back(),
    );
    assert_eq!(after, kept.passing_over([rev("rev_3")]));
    let mut late = alias.clone();
    late.promote(&rev("rev_3"), RevisionStatus::Ready, alias.version()).unwrap();
    assert_eq!(store.save_alias(&shop, &late, alias.version()).await, Err(DeploymentStoreError::Conflict));
    promoted(store, "prj_a", &["rev_1"]).await;
}

/// "unfiltered": the branch falls back to nothing older. Production goes on serving what it was pointed at.
pub async fn routes_no_removed_deployment_but_the_one_production_serves(store: &impl DeploymentStore) {
    let ready = |id| preview(id, "prj_a", RevisionStatus::Ready);
    made(store, ["rev_1", "rev_2", "rev_3"].map(ready)).await;
    promoted(store, "prj_a", &["rev_2"]).await;
    let production = ("shop.app", "rev_2");
    assert_eq!(addresses(store, "prj_a").await, served(&[production, ("feature-login--shop.pre", "rev_3")]));
    assert_eq!(removes(store, Some("rev_3"), at(9, "ada")).await.unwrap().len(), 3);
    assert_eq!(addresses(store, "prj_a").await, served(&[production]));
    let standing = store.standing(&[project("prj_a")]).await.unwrap().remove(0);
    assert_eq!(standing.production.map(|r| r.id), Some(rev("rev_2")), "its custom domains find it too");
    made(store, [ready("rev_4")]).await;
    assert_eq!(addresses(store, "prj_a").await, served(&[production, ("feature-login--shop.pre", "rev_4")]));
}

/// Two branches whose names make one address: it passes to the other's newest ready deployment.
pub async fn gives_an_address_two_branches_share_to_the_other(store: &impl DeploymentStore) {
    let other = |id, status| Revision { branch: "feature-login".to_owned(), ..preview(id, "prj_a", status) };
    let ready = RevisionStatus::Ready;
    made(store, [other("rev_1", ready), other("rev_2", ready), other("rev_3", RevisionStatus::Failed)]).await;
    made(store, [preview("rev_4", "prj_a", ready)]).await;
    assert_eq!(addresses(store, "prj_a").await, served(&[("feature-login--shop.pre", "rev_4")]));
    assert_eq!(removes(store, None, at(9, "ada")).await.unwrap(), ["rev_4"]);
    assert_eq!(addresses(store, "prj_a").await, served(&[("feature-login--shop.pre", "rev_2")]));
}

#[macro_export]
macro_rules! removed_deployments_contract {
    (async $make:expr, $run:path) => {
        mod removed_deployments_contract {
            #[allow(unused_imports)]
            use super::*;
            $crate::__contract_cases!(deployment_store_removed; async $make, $run;
                removes_every_deployment_of_a_branch_in_one_step,
                says_which_of_the_revisions_named_were_removed,
                says_which_of_the_revisions_named_are_gone,
                keeps_a_deployment_removed_whose_build_ends_later,
                never_removes_productions_build_of_a_promoted_preview,
                removes_only_up_to_the_newest_that_is_named,
                refuses_a_newest_that_is_not_the_branchs,
                marks_nothing_more_when_asked_again,
                sends_a_promote_that_read_before_a_removal_back,
                routes_no_removed_deployment_but_the_one_production_serves,
                gives_an_address_two_branches_share_to_the_other);
        }
    };
    ($make:expr) => {
        mod removed_deployments_contract {
            #[allow(unused_imports)]
            use super::*;
            $crate::__contract_cases!(deployment_store_removed; sync $make;
                removes_every_deployment_of_a_branch_in_one_step,
                says_which_of_the_revisions_named_were_removed,
                says_which_of_the_revisions_named_are_gone,
                keeps_a_deployment_removed_whose_build_ends_later,
                never_removes_productions_build_of_a_promoted_preview,
                removes_only_up_to_the_newest_that_is_named,
                refuses_a_newest_that_is_not_the_branchs,
                marks_nothing_more_when_asked_again,
                sends_a_promote_that_read_before_a_removal_back,
                routes_no_removed_deployment_but_the_one_production_serves,
                gives_an_address_two_branches_share_to_the_other);
        }
    };
}
