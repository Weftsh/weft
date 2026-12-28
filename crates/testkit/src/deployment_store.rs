//! The `DeploymentStore` contract: `weft_testkit::deployment_store_contract!((store, guard))`.

use weft_domain::{
    Cron, ProductionAlias, ProjectId, Revision, RevisionId, RevisionStatus, Running, ScreenshotToken, Site,
    SmokeTest, Timestamp, Worker,
};
use weft_ports::{DeploymentStore, DeploymentStoreError};

pub use crate::deployment_store_stops::*;

pub(crate) fn project(id: &str) -> ProjectId {
    ProjectId::parse(id).unwrap()
}

pub(crate) fn rev(id: &str) -> RevisionId {
    RevisionId::parse(id).unwrap()
}

pub fn revision(id: &str, project_id: &str, status: RevisionStatus, at: u64) -> Revision {
    Revision {
        id: rev(id),
        project: project(project_id),
        branch: "main".to_owned(),
        environment: weft_domain::EnvTarget::Production,
        commit: Some("abc123".to_owned()),
        commit_message: None,
        status,
        failure: None,
        warnings: Vec::new(),
        running: None,
        smoke: None,
        github: None,
        promoted_from: None,
        stops: 0,
        removed: None,
        created_at: Timestamp::from_millis(at),
    }
}

pub async fn lists_a_projects_revisions_newest_first(store: &impl DeploymentStore) {
    store.add_revision(revision("rev_1", "prj_a", RevisionStatus::Ready, 1)).await.unwrap();
    store.add_revision(revision("rev_2", "prj_b", RevisionStatus::Ready, 2)).await.unwrap();
    store.add_revision(revision("rev_3", "prj_a", RevisionStatus::Building, 3)).await.unwrap();
    let ids: Vec<String> =
        store.revisions(&project("prj_a")).await.unwrap().iter().map(|r| r.id.to_string()).collect();
    assert_eq!(ids, ["rev_3", "rev_1"]);
    assert_eq!(store.revision(&project("prj_a"), &rev("rev_2")).await.unwrap(), None, "rev_2 is prj_b's");
}

pub async fn records_how_a_build_finished(store: &impl DeploymentStore) {
    // A deploy of a branch: which commit it is, the build says.
    let branch_tip = Revision { commit: None, ..revision("rev_1", "prj_a", RevisionStatus::Building, 1) };
    store.add_revision(branch_tip).await.unwrap();
    store.add_revision(revision("rev_2", "prj_a", RevisionStatus::Building, 2)).await.unwrap();
    store.add_revision(revision("rev_3", "prj_a", RevisionStatus::Building, 3)).await.unwrap();
    let warnings = vec!["vercel.json: regions: ignored".to_owned(), "vercel.json: crons: not run".to_owned()];
    let built = Some("a".repeat(40));
    store
        .set_status(
            &project("prj_a"),
            &rev("rev_1"),
            RevisionStatus::Ready,
            None,
            warnings.clone(),
            built.clone(),
            None,
        )
        .await
        .unwrap();
    let why = Some("`npm run build` exited with 1".to_owned());
    store
        .set_status(
            &project("prj_a"),
            &rev("rev_2"),
            RevisionStatus::Failed,
            why.clone(),
            Vec::new(),
            None,
            None,
        )
        .await
        .unwrap();
    let found = store.revision(&project("prj_a"), &rev("rev_1")).await.unwrap().unwrap();
    let said = (found.status, found.failure, found.warnings);
    assert_eq!(said, (RevisionStatus::Ready, None, warnings.clone()));
    assert_eq!(found.commit, built, "the commit the build reports is kept");
    let other = Some("b".repeat(40));
    store
        .set_status(&project("prj_a"), &rev("rev_1"), RevisionStatus::Ready, None, warnings, other, None)
        .await
        .unwrap();
    let again = store.revision(&project("prj_a"), &rev("rev_1")).await.unwrap().unwrap();
    assert_eq!(again.commit, built, "and never replaced");
    let failed = store.revision(&project("prj_a"), &rev("rev_2")).await.unwrap().unwrap();
    assert_eq!((failed.status, failed.failure, failed.warnings), (RevisionStatus::Failed, why, Vec::new()));
    // Skipped by the project's own rules (decision 0068), with what skipped it.
    let skipped = Some("vercel.json's git.deploymentEnabled turns off deploys of `docs`".to_owned());
    store
        .set_status(
            &project("prj_a"),
            &rev("rev_3"),
            RevisionStatus::Skipped,
            skipped.clone(),
            Vec::new(),
            None,
            None,
        )
        .await
        .unwrap();
    let found = store.revision(&project("prj_a"), &rev("rev_3")).await.unwrap().unwrap();
    assert_eq!((found.status, found.failure), (RevisionStatus::Skipped, skipped));
    let missing = store
        .set_status(&project("prj_a"), &rev("rev_9"), RevisionStatus::Ready, None, Vec::new(), None, None)
        .await;
    assert_eq!(missing, Err(DeploymentStoreError::UnknownRevision(rev("rev_9"))));
}

/// What a revision's build found it runs is kept whole, replaced when it is recorded again, and read back with it,
/// in a list of many projects too.
pub async fn keeps_what_a_revision_runs(store: &impl DeploymentStore) {
    store.add_revision(revision("rev_1", "prj_a", RevisionStatus::Ready, 1)).await.unwrap();
    let found = store.revision(&project("prj_a"), &rev("rev_1")).await.unwrap().unwrap();
    assert_eq!(found.running, None, "nothing until its build says");
    let server =
        Site::Server { command: "python3 server.py".to_owned(), framework: Some("nextjs".to_owned()) };
    let pnpm = weft_domain::ManagerVersion {
        tool: weft_domain::ManagerTool::Pnpm,
        version: weft_domain::Version::new(9, 15, 0),
    };
    let running = Running {
        site: server,
        toolchain: Some(weft_domain::Toolchain {
            node: weft_domain::Version::new(20, 18, 1),
            manager: Some(pnpm),
            bun: None,
            program: None,
        }),
        functions: vec!["api/hello".to_owned()],
        workers: vec![Worker { name: "emails".to_owned(), command: "python3 emails.py".to_owned() }],
        crons: vec![Cron::path("/api/nightly", "0 3 * * *")],
        no_site: true,
    };
    store.set_running(&project("prj_a"), &rev("rev_1"), running.clone()).await.unwrap();
    let found = store.revision(&project("prj_a"), &rev("rev_1")).await.unwrap().unwrap();
    assert_eq!(found.running.as_ref(), Some(&running));
    let files = Running { site: Site::Files { directory: Some("out".to_owned()) }, ..running.clone() };
    store.set_running(&project("prj_a"), &rev("rev_1"), files.clone()).await.unwrap();
    let standing = store.standing(&[project("prj_a")]).await.unwrap();
    assert_eq!(standing[0].newest.as_ref().and_then(|r| r.running.as_ref()), Some(&files));
    let missing = store.set_running(&project("prj_a"), &rev("rev_9"), running).await;
    assert_eq!(missing, Err(DeploymentStoreError::UnknownRevision(rev("rev_9"))));
}

pub async fn starts_every_project_with_an_empty_alias(store: &impl DeploymentStore) {
    let alias = store.alias(&project("prj_new")).await.unwrap();
    assert_eq!((alias.current(), alias.version()), (None, 0));
}

pub async fn saves_the_alias_only_if_nobody_changed_it_since_it_was_read(store: &impl DeploymentStore) {
    let p = project("prj_a");
    let read = store.alias(&p).await.unwrap();
    let mut first = read.clone();
    first.promote(&rev("rev_1"), RevisionStatus::Ready, read.version()).unwrap();
    let mut second = read.clone();
    second.promote(&rev("rev_2"), RevisionStatus::Ready, read.version()).unwrap();
    store.save_alias(&p, &first, read.version()).await.unwrap();
    assert_eq!(store.save_alias(&p, &second, read.version()).await, Err(DeploymentStoreError::Conflict));
    assert_eq!(store.alias(&p).await.unwrap().current(), Some(&rev("rev_1")));
}

pub async fn keeps_a_rollback_holding_until_something_is_promoted(store: &impl DeploymentStore) {
    let p = project("prj_1");
    let mut alias = ProductionAlias::default();
    alias.promote(&rev("rev_1"), RevisionStatus::Ready, 0).unwrap();
    alias.promote(&rev("rev_2"), RevisionStatus::Ready, 1).unwrap();
    store.save_alias(&p, &alias, 0).await.unwrap();
    alias.rollback(2).unwrap();
    store.save_alias(&p, &alias, 2).await.unwrap();
    let stored = store.alias(&p).await.unwrap();
    assert_eq!((stored.current(), stored.rolled_back()), (Some(&rev("rev_1")), true));
    assert_eq!(stored, alias, "the alias comes back whole");
}

pub async fn keeps_what_a_person_passed_over_until_they_promote_again(store: &impl DeploymentStore) {
    let p = project("prj_1");
    let mut alias = ProductionAlias::default();
    alias.promote(&rev("rev_1"), RevisionStatus::Ready, 0).unwrap();
    let alias = alias.passing_over([rev("rev_3"), rev("rev_2")]);
    store.save_alias(&p, &alias, 0).await.unwrap();
    let mut stored = store.alias(&p).await.unwrap();
    assert_eq!(stored, alias, "the alias comes back whole");
    stored.promote(&rev("rev_2"), RevisionStatus::Ready, 1).unwrap();
    store.save_alias(&p, &stored, 1).await.unwrap();
    assert!(store.alias(&p).await.unwrap().passed_over().is_empty());
}

pub async fn keeps_each_projects_alias_apart(store: &impl DeploymentStore) {
    let mut alias = ProductionAlias::default();
    alias.promote(&rev("rev_1"), RevisionStatus::Ready, 0).unwrap();
    store.save_alias(&project("prj_a"), &alias, 0).await.unwrap();
    assert_eq!(store.alias(&project("prj_b")).await.unwrap().current(), None);
}

pub async fn says_where_many_projects_stand_at_once(store: &impl DeploymentStore) {
    store.add_revision(revision("rev_1", "prj_a", RevisionStatus::Ready, 1)).await.unwrap();
    store.add_revision(revision("rev_2", "prj_a", RevisionStatus::Building, 2)).await.unwrap();
    store.add_revision(revision("rev_3", "prj_b", RevisionStatus::Failed, 3)).await.unwrap();
    let mut alias = ProductionAlias::default();
    alias.promote(&rev("rev_1"), RevisionStatus::Ready, 0).unwrap();
    store.save_alias(&project("prj_a"), &alias, 0).await.unwrap();
    let asked = [project("prj_b"), project("prj_none"), project("prj_a")];
    let standing = store.standing(&asked).await.unwrap();
    let projects: Vec<String> = standing.iter().map(|s| s.project.to_string()).collect();
    assert_eq!(
        projects,
        ["prj_b", "prj_none", "prj_a"],
        "in the order asked, a project with nothing included"
    );
    assert_eq!(standing[0].newest, Some(revision("rev_3", "prj_b", RevisionStatus::Failed, 3)));
    assert_eq!(standing[0].production, None, "nothing promoted");
    assert_eq!((&standing[1].newest, &standing[1].production), (&None, &None));
    assert_eq!(standing[2].newest, Some(revision("rev_2", "prj_a", RevisionStatus::Building, 2)));
    assert_eq!(standing[2].production, Some(revision("rev_1", "prj_a", RevisionStatus::Ready, 1)));
    assert_eq!(store.standing(&[]).await.unwrap(), Vec::new());
    assert_eq!(store.in_production(&asked).await.unwrap(), [project("prj_a")].into());
    assert!(store.in_production(&asked[..2]).await.unwrap().is_empty(), "of those asked alone");
}

/// What a server's routing table reads of many projects at once (decision 0162): the revision production serves, and
/// the newest ready build of each branch, newest first; never one that failed, still builds or is older, nor
/// production's build of a branch's promoted preview (decision 0248).
pub async fn routes_the_newest_ready_build_of_each_branch(store: &impl DeploymentStore) {
    let feature = |id: &str, status, at| Revision {
        branch: "feature/login".to_owned(),
        environment: weft_domain::EnvTarget::Preview,
        ..revision(id, "prj_a", status, at)
    };
    store.add_revision(revision("rev_1", "prj_a", RevisionStatus::Ready, 1)).await.unwrap();
    store.add_revision(feature("rev_2", RevisionStatus::Ready, 2)).await.unwrap();
    store.add_revision(revision("rev_3", "prj_a", RevisionStatus::Ready, 3)).await.unwrap();
    store.add_revision(feature("rev_4", RevisionStatus::Failed, 4)).await.unwrap();
    store.add_revision(revision("rev_5", "prj_a", RevisionStatus::Building, 5)).await.unwrap();
    store.add_revision(revision("rev_6", "prj_b", RevisionStatus::Ready, 6)).await.unwrap();
    let promoted = Revision {
        environment: weft_domain::EnvTarget::Production,
        promoted_from: Some(rev("rev_2")),
        ..feature("rev_7", RevisionStatus::Ready, 7)
    };
    store.add_revision(promoted.clone()).await.unwrap();
    assert_eq!(store.revision(&project("prj_a"), &rev("rev_7")).await.unwrap(), Some(promoted));
    let mut alias = ProductionAlias::default();
    alias.promote(&rev("rev_1"), RevisionStatus::Ready, 0).unwrap();
    store.save_alias(&project("prj_a"), &alias, 0).await.unwrap();
    let asked = [project("prj_b"), project("prj_none"), project("prj_a")];
    let routed = store.routed(&asked).await.unwrap();
    let read: Vec<(String, Option<String>, Vec<String>)> = routed
        .iter()
        .map(|r| {
            let ready = r.ready.iter().map(|r| r.id.to_string()).collect();
            (r.project.to_string(), r.production.as_ref().map(ToString::to_string), ready)
        })
        .collect();
    let expected = [
        ("prj_b".to_owned(), None, vec!["rev_6".to_owned()]),
        ("prj_none".to_owned(), None, Vec::new()),
        ("prj_a".to_owned(), Some("rev_1".to_owned()), vec!["rev_3".to_owned(), "rev_2".to_owned()]),
    ];
    assert_eq!(read, expected, "in the order asked, a project with nothing included");
    assert_eq!(routed[2].ready[1], feature("rev_2", RevisionStatus::Ready, 2), "each read back whole");
    assert_eq!(store.routed(&[]).await.unwrap(), Vec::new());
}

/// How a revision's preview answered its smoke test is kept whole, replaced when it is recorded again, and read back
/// with it, in a list of many projects too.
pub async fn keeps_how_a_previews_smoke_test_went(store: &impl DeploymentStore) {
    store.add_revision(revision("rev_1", "prj_a", RevisionStatus::Ready, 1)).await.unwrap();
    let found = store.revision(&project("prj_a"), &rev("rev_1")).await.unwrap().unwrap();
    assert_eq!(found.smoke, None, "nothing until its server says");
    let token = ScreenshotToken::parse("0123456789abcdef0123456789abcdef").unwrap();
    let answered = SmokeTest { status: Some(200), millis: 312, note: None, screenshot: Some(token) };
    store.set_smoke(&project("prj_a"), &rev("rev_1"), answered.clone()).await.unwrap();
    let found = store.revision(&project("prj_a"), &rev("rev_1")).await.unwrap().unwrap();
    assert_eq!(found.smoke.as_ref(), Some(&answered));
    let silent = SmokeTest {
        status: None,
        millis: 30_000,
        note: Some("nothing answered".to_owned()),
        screenshot: None,
    };
    store.set_smoke(&project("prj_a"), &rev("rev_1"), silent.clone()).await.unwrap();
    let standing = store.standing(&[project("prj_a")]).await.unwrap();
    assert_eq!(standing[0].newest.as_ref().and_then(|r| r.smoke.as_ref()), Some(&silent));
    let missing = store.set_smoke(&project("prj_a"), &rev("rev_9"), answered).await;
    assert_eq!(missing, Err(DeploymentStoreError::UnknownRevision(rev("rev_9"))));
}

pub async fn keeps_what_github_said_of_a_revision(store: &impl DeploymentStore) {
    let said = weft_domain::GitHubIds::new(Some(117_716_146), Some("Ada-L"), Some(7));
    let pushed =
        Revision { github: Some(said.clone()), ..revision("rev_1", "prj_a", RevisionStatus::Ready, 1) };
    store.add_revision(pushed).await.unwrap();
    store.add_revision(revision("rev_2", "prj_a", RevisionStatus::Ready, 2)).await.unwrap();
    let read = store.revision(&project("prj_a"), &rev("rev_1")).await.unwrap().unwrap();
    assert_eq!(read.github, Some(said), "read back as GitHub said it, the login's case kept");
    let unsaid = store.revision(&project("prj_a"), &rev("rev_2")).await.unwrap().unwrap();
    assert_eq!(unsaid.github, None, "a revision GitHub said nothing of reads back as nothing");
    let listed = store.revisions(&project("prj_a")).await.unwrap();
    assert_eq!(listed.iter().map(|r| r.github.is_some()).collect::<Vec<_>>(), [false, true]);
}

/// What a build's configuration and its last lines say, and the message of its commit.
pub async fn takes_text_whatever_a_program_put_in_it(store: &impl DeploymentStore) {
    let (shop, id, said) = (project("prj_a"), rev("rev_1"), || Some(crate::HOSTILE.to_owned()));
    store.add_revision(revision("rev_1", "prj_a", RevisionStatus::Building, 1)).await.unwrap();
    let warnings = vec![crate::HOSTILE.to_owned()];
    store.set_status(&shop, &id, RevisionStatus::Failed, said(), warnings, None, said()).await.unwrap();
    let found = store.revision(&shop, &id).await.unwrap().unwrap();
    assert_eq!(found.failure.as_deref(), Some(crate::HOSTILE_KEPT));
    assert_eq!(found.warnings, [crate::HOSTILE_KEPT]);
    assert_eq!(found.commit_message.as_deref(), Some(crate::HOSTILE_KEPT));
    let pushed =
        Revision { commit_message: said(), ..revision("rev_2", "prj_a", RevisionStatus::Building, 2) };
    store.add_revision(pushed).await.unwrap();
    let pushed = store.revision(&shop, &rev("rev_2")).await.unwrap().unwrap();
    assert_eq!(pushed.commit_message.as_deref(), Some(crate::HOSTILE_KEPT));
}

pub async fn says_which_of_the_revisions_named_are_a_projects(store: &impl DeploymentStore) {
    for (id, of) in [("rev_1", "prj_a"), ("rev_2", "prj_a"), ("rev_3", "prj_b")] {
        store.add_revision(revision(id, of, RevisionStatus::Ready, 1)).await.unwrap();
    }
    let pair = |(of, id): (&str, &str)| (project(of), rev(id));
    let (first, third) = (("prj_a", "rev_1"), ("prj_b", "rev_3"));
    // Each of these is there, but under the other's project: only as a pair is it told that they do not belong together.
    let crossed = [("prj_a", "rev_3"), ("prj_b", "rev_1")];
    let named = [first, third, crossed[0], crossed[1], ("prj_a", "rev_9"), ("prj_z", "rev_2")];
    let known = store.known(&named.map(pair).into()).await.unwrap();
    assert_eq!(known, [first, third].map(pair).into());
    assert!(store.known(&[].into()).await.unwrap().is_empty());
}

pub async fn says_which_of_the_revisions_named_are_building(store: &impl DeploymentStore) {
    let (building, ready) = (RevisionStatus::Building, RevisionStatus::Ready);
    let made = [("rev_1", "prj_a", building), ("rev_2", "prj_a", ready), ("rev_3", "prj_a", building)];
    let others = [("rev_4", "prj_b", building), ("rev_5", "prj_c", building)];
    for (id, of, status) in made.into_iter().chain(others) {
        store.add_revision(revision(id, of, status, 1)).await.unwrap();
    }
    let (both, named) = (["prj_a", "prj_b"].map(project), ["rev_1", "rev_2", "rev_4", "rev_5", "rev_9"]);
    let found = store.building(&both, &named.map(rev).into()).await.unwrap();
    assert_eq!(found, ["rev_1", "rev_4"].map(rev).into());
    assert!(store.building(&both, &std::collections::BTreeSet::new()).await.unwrap().is_empty());
}

#[macro_export]
macro_rules! deployment_store_contract {
    (async $make:expr, $run:path) => {
        mod deployment_store_contract {
            #[allow(unused_imports)]
            use super::*;
            $crate::__contract_cases!(deployment_store; async $make, $run; lists_a_projects_revisions_newest_first,
                records_how_a_build_finished,
                takes_text_whatever_a_program_put_in_it,
                says_which_of_the_revisions_named_are_a_projects,
                says_which_of_the_revisions_named_are_building,
                keeps_what_a_revision_runs, keeps_how_many_stops_its_project_had,
                keeps_how_a_previews_smoke_test_went,
                keeps_what_github_said_of_a_revision,
                starts_every_project_with_an_empty_alias,
                saves_the_alias_only_if_nobody_changed_it_since_it_was_read,
                keeps_a_rollback_holding_until_something_is_promoted,
                keeps_what_a_person_passed_over_until_they_promote_again,
                keeps_each_projects_alias_apart,
                says_where_many_projects_stand_at_once,
                routes_the_newest_ready_build_of_each_branch);
        }
    };
    ($make:expr) => {
        mod deployment_store_contract {
            #[allow(unused_imports)]
            use super::*;
            $crate::__contract_cases!(deployment_store; sync $make; lists_a_projects_revisions_newest_first,
                records_how_a_build_finished,
                takes_text_whatever_a_program_put_in_it,
                says_which_of_the_revisions_named_are_a_projects,
                says_which_of_the_revisions_named_are_building,
                keeps_what_a_revision_runs, keeps_how_many_stops_its_project_had,
                keeps_how_a_previews_smoke_test_went,
                keeps_what_github_said_of_a_revision,
                starts_every_project_with_an_empty_alias,
                saves_the_alias_only_if_nobody_changed_it_since_it_was_read,
                keeps_a_rollback_holding_until_something_is_promoted,
                keeps_what_a_person_passed_over_until_they_promote_again,
                keeps_each_projects_alias_apart,
                says_where_many_projects_stand_at_once,
                routes_the_newest_ready_build_of_each_branch);
        }
    };
}
