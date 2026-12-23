use std::time::Duration;

use super::*;
use crate::job::Lease;

fn at(seconds: u64) -> Timestamp {
    Timestamp::from_millis(seconds * 1_000)
}

fn server() -> ServerId {
    ServerId::parse("srv_b").unwrap()
}

/// The deploy of rev_1, which may be tried `max` times.
fn deploy(max: u32) -> Job {
    Job {
        id: crate::JobId::parse("job_1").unwrap(),
        kind: JobKind::Build {
            project: crate::ProjectId::parse("prj_1").unwrap(),
            revision: RevisionId::parse("rev_1").unwrap(),
            repo: crate::RepoRef::parse("acme/shop").unwrap(),
            branch: "main".to_owned(),
            environment: crate::EnvTarget::Production,
            commit: None,
            root: None,
            pushed: true,
            again: None,
            ahead: false,
        },
        lease: Lease::new(max, 1),
        created_at: at(0),
    }
}

fn prebuild(max: u32) -> Job {
    let deploy = deploy(max);
    Job { kind: deploy.kind.ahead().unwrap(), ..deploy }
}

/// `job`, leased to `srv_b` until second 30.
fn held(mut job: Job) -> Job {
    job.lease.claim(&server(), at(0), Duration::from_secs(30)).unwrap();
    job
}

fn ended(job: Job, outcome: Result<(), String>) -> Job {
    let mut job = held(job);
    job.lease.finish(&server(), at(1), outcome).unwrap();
    job
}

#[test]
fn a_deploy_and_its_prebuild_name_each_other_and_nothing_else_has_a_job_beside_it() {
    let (deploy, prebuild) = (deploy(1).kind, prebuild(1).kind);
    assert_eq!(deploy.beside(), Some(prebuild.idempotency_key()));
    assert_eq!(prebuild.beside(), Some(deploy.idempotency_key()));
    let mut rebuild = deploy;
    let JobKind::Build { again, .. } = &mut rebuild else { unreachable!("a build") };
    *again = Some(crate::Rebuild { server: server(), folder: "f1".to_owned(), round: 1 });
    assert_eq!(rebuild.beside(), None);
}

#[test]
fn a_prebuild_is_handed_out_only_beside_a_deploys_job_that_waits() {
    let may = |deploy: Option<Job>, now| prebuild(1).may_be_handed_out(deploy.as_ref(), at(now));
    assert!(may(Some(deploy(1)), 0));
    assert!(!may(Some(held(deploy(2))), 29));
    assert!(may(Some(held(deploy(2))), 30), "its lease ran out, with an attempt left");
    assert!(!may(Some(held(deploy(1))), 30), "it was its last attempt");
    assert!(!may(Some(ended(deploy(2), Ok(()))), 30));
    assert!(!may(None, 0));
}

#[test]
fn a_deploys_job_is_held_back_only_by_a_live_lease_on_its_prebuild() {
    let may = |prebuild: Option<Job>, now| deploy(1).may_be_handed_out(prebuild.as_ref(), at(now));
    assert!(!may(Some(held(prebuild(2))), 29));
    assert!(may(Some(held(prebuild(2))), 30));
    assert!(may(Some(held(prebuild(1))), 30), "also when that was the last attempt");
    for other in [Some(prebuild(1)), Some(ended(prebuild(1), Ok(()))), None] {
        assert!(may(other.clone(), 0), "{other:?}");
    }
    assert!(!held(deploy(2)).may_be_handed_out(None, at(29)), "nor is it, held itself");
}

#[test]
fn a_prebuild_is_held_only_while_the_lease_is_live() {
    assert_eq!(Prebuild::of(&prebuild(1), at(0)), Prebuild::Queued);
    assert_eq!(Prebuild::of(&held(prebuild(1)), at(29)), Prebuild::Held(server()));
    assert_eq!(
        Prebuild::of(&held(prebuild(1)), at(30)),
        Prebuild::Queued,
        "until its last attempt is failed"
    );
    assert_eq!(Prebuild::of(&ended(prebuild(1), Ok(())), at(2)), Prebuild::Done);
    let failed = ended(prebuild(1), Err("no".to_owned()));
    assert_eq!(Prebuild::of(&failed, at(2)), Prebuild::Failed("no".to_owned()));
}
