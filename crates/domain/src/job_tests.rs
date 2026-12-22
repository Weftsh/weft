use proptest::prelude::*;

use super::*;

const LEASE: Duration = Duration::from_secs(30);

fn server(id: &str) -> ServerId {
    ServerId::parse(id).unwrap()
}

fn at(seconds: u64) -> Timestamp {
    Timestamp::from_millis(seconds * 1_000)
}

#[test]
fn hands_a_queued_job_to_one_server() {
    let mut job = Lease::new(3, 10);
    job.claim(&server("s1"), at(0), LEASE).unwrap();
    assert_eq!(job.claim(&server("s2"), at(1), LEASE), Err(LeaseError::NotClaimable));
    assert_eq!(job.attempts, 1);
}

#[test]
fn lets_the_holder_renew_and_finish() {
    let mut job = Lease::new(3, 10);
    job.claim(&server("s1"), at(0), LEASE).unwrap();
    job.renew(&server("s1"), at(20), LEASE).unwrap();
    job.finish(&server("s1"), at(45), Ok(())).unwrap();
    assert_eq!(job.state, JobState::Succeeded);
}

#[test]
fn gives_a_quiet_servers_job_to_another_and_ignores_the_first_when_it_returns() {
    let mut job = Lease::new(3, 10);
    job.claim(&server("s1"), at(0), LEASE).unwrap();
    job.claim(&server("s2"), at(31), LEASE).unwrap();
    assert_eq!(job.finish(&server("s1"), at(32), Ok(())), Err(LeaseError::NotHolder));
    assert_eq!(job.renew(&server("s1"), at(32), LEASE), Err(LeaseError::NotHolder));
    job.finish(&server("s2"), at(40), Err("npm run build exited with 1".into())).unwrap();
    assert_eq!(job.state, JobState::Failed { reason: "npm run build exited with 1".into() });
}

#[test]
fn refuses_a_report_after_the_lease_ran_out_even_from_the_last_holder() {
    let mut job = Lease::new(3, 10);
    job.claim(&server("s1"), at(0), LEASE).unwrap();
    assert_eq!(job.finish(&server("s1"), at(30), Ok(())), Err(LeaseError::NotHolder));
}

#[test]
fn fails_a_job_once_every_attempt_has_run_out() {
    let mut job = Lease::new(2, 10);
    job.claim(&server("s1"), at(0), LEASE).unwrap();
    assert!(!job.expire(at(31)), "one attempt is left, so the job goes back to the queue");
    job.claim(&server("s2"), at(31), LEASE).unwrap();
    assert!(!job.claimable(at(62)), "no attempts left");
    assert!(job.expire(at(62)));
    assert!(matches!(job.state, JobState::Failed { .. }));
}

#[test]
fn never_reopens_a_finished_job() {
    let mut job = Lease::new(3, 10);
    job.claim(&server("s1"), at(0), LEASE).unwrap();
    job.finish(&server("s1"), at(1), Ok(())).unwrap();
    assert_eq!(job.claim(&server("s2"), at(100), LEASE), Err(LeaseError::NotClaimable));
    assert_eq!(job.finish(&server("s1"), at(2), Err("late".into())), Err(LeaseError::Finished));
}

/// An agent cut off past its lease comes back after another finished the job: its report of the same outcome is no retry.
#[test]
fn tells_only_the_server_that_finished_a_job_that_it_is_finished() {
    let mut job = Lease::new(3, 10);
    job.claim(&server("s1"), at(0), LEASE).unwrap();
    job.claim(&server("s2"), at(31), LEASE).unwrap();
    job.finish(&server("s2"), at(40), Ok(())).unwrap();
    assert_eq!(job.finish(&server("s1"), at(41), Ok(())), Err(LeaseError::NotHolder));
    assert_eq!(job.finish(&server("s2"), at(41), Ok(())), Err(LeaseError::Finished), "a retry");
    job.ended_by = None;
    assert_eq!(
        job.finish(&server("s2"), at(42), Ok(())),
        Err(LeaseError::NotHolder),
        "finished before it was kept"
    );
}

#[test]
fn stops_renewing_a_job_that_runs_too_long() {
    let mut job = Lease::new(3, 2);
    job.claim(&server("s1"), at(0), LEASE).unwrap();
    job.renew(&server("s1"), at(10), LEASE).unwrap();
    job.renew(&server("s1"), at(20), LEASE).unwrap();
    assert_eq!(job.renew(&server("s1"), at(30), LEASE), Err(LeaseError::TimeLimit));
    job.claim(&server("s2"), at(50), LEASE).unwrap();
    assert_eq!(job.renewals, 0, "a new attempt starts with its full time");
}

#[derive(Debug, Clone)]
enum Step {
    Claim(u8),
    Renew(u8),
    Finish(u8, bool),
    Expire,
    Wait(u64),
}

fn step() -> impl Strategy<Value = Step> {
    prop_oneof![
        (0..3u8).prop_map(Step::Claim),
        (0..3u8).prop_map(Step::Renew),
        (0..3u8, any::<bool>()).prop_map(|(s, ok)| Step::Finish(s, ok)),
        Just(Step::Expire),
        (0..40u64).prop_map(Step::Wait),
    ]
}

proptest! {
    /// Whatever servers do and however time passes: attempts never exceed the limit, a finished job stays
    /// finished, and only the server holding a live lease ever finishes it.
    #[test]
    fn the_lease_rules_hold_for_any_interleaving(steps in prop::collection::vec(step(), 0..60)) {
        let mut job = Lease::new(3, 10);
        let mut now = 0u64;
        for step in steps {
            let before = job.clone();
            let t = at(now);
            match step {
                Step::Claim(s) => { let _ = job.claim(&server(&format!("s{s}")), t, LEASE); }
                Step::Renew(s) => { let _ = job.renew(&server(&format!("s{s}")), t, LEASE); }
                Step::Finish(s, ok) => {
                    let who = server(&format!("s{s}"));
                    let outcome = if ok { Ok(()) } else { Err("x".to_owned()) };
                    if job.finish(&who, t, outcome).is_ok() {
                        let held = matches!(&before.state, JobState::Leased { server, until } if *server == who && t < *until);
                        prop_assert!(held, "{who} finished without a live lease: {before:?}");
                    }
                }
                Step::Expire => { job.expire(t); }
                Step::Wait(seconds) => now += seconds,
            }
            prop_assert!(job.attempts <= job.max_attempts);
            let finished = |s: &JobState| matches!(s, JobState::Succeeded | JobState::Failed { .. });
            prop_assert!(!finished(&before.state) || before.state == job.state, "a finished job changed");
        }
    }
}

#[test]
fn keys_a_rebuild_by_its_server_and_data_folder_apart_from_the_deploys_build() {
    let build = |again: Option<Rebuild>| JobKind::Build {
        project: crate::ProjectId::parse("prj_1").unwrap(),
        revision: crate::RevisionId::parse("rev_1").unwrap(),
        repo: crate::RepoRef::parse("acme/shop").unwrap(),
        branch: "main".to_owned(),
        environment: crate::EnvTarget::Production,
        commit: Some("a".repeat(40)),
        root: None,
        pushed: false,
        again,
        ahead: false,
    };
    let again = |folder: &str| Some(Rebuild { server: server("s2"), folder: folder.to_owned(), round: 7 });
    assert_eq!(build(None).idempotency_key(), "build:rev_1");
    assert_eq!(build(again("f1")).idempotency_key(), "rebuild:rev_1:s2:f1:7");
    assert_ne!(build(again("f1")).idempotency_key(), build(again("f2")).idempotency_key());
    assert_eq!((build(None).only_for(), build(again("f1")).only_for()), (None, Some(&server("s2"))));
    assert_eq!((build(None).name(), build(again("f1")).name()), ("build", "rebuild"));
}

#[test]
fn keys_a_prebuild_by_its_revision_beside_the_deploys_build_for_any_build_server() {
    let deploy = JobKind::Build {
        project: crate::ProjectId::parse("prj_1").unwrap(),
        revision: crate::RevisionId::parse("rev_1").unwrap(),
        repo: crate::RepoRef::parse("acme/shop").unwrap(),
        branch: "main".to_owned(),
        environment: crate::EnvTarget::Production,
        commit: None,
        root: None,
        pushed: true,
        again: None,
        ahead: false,
    };
    let ahead = deploy.ahead().unwrap();
    assert_eq!(
        (ahead.idempotency_key(), ahead.pending_key(), ahead.only_for()),
        ("prebuild:rev_1".to_owned(), None, None)
    );
    assert!(ahead.is_ahead() && !ahead.is_deploy() && deploy.is_deploy());
    assert_eq!(ahead.revision(), deploy.revision());
    assert_eq!((deploy.name(), ahead.name()), ("build", "prebuild"));
    assert_eq!(ahead.ahead(), None, "a prebuild has no prebuild of its own");
    let JobKind::Build { pushed, .. } = &ahead else { unreachable!("a build") };
    assert!(pushed, "its project's rules may skip it, as they may the deploy");
}

#[test]
fn asks_for_a_rebuild_that_gave_up_again_in_the_next_round_but_never_two_at_once() {
    let build = |round: u64| JobKind::Build {
        project: crate::ProjectId::parse("prj_1").unwrap(),
        revision: crate::RevisionId::parse("rev_1").unwrap(),
        repo: crate::RepoRef::parse("acme/shop").unwrap(),
        branch: "main".to_owned(),
        environment: crate::EnvTarget::Production,
        commit: Some("a".repeat(40)),
        root: None,
        pushed: false,
        again: Some(Rebuild { server: server("s2"), folder: "f1".to_owned(), round }),
        ahead: false,
    };
    assert_ne!(build(1).idempotency_key(), build(2).idempotency_key(), "a new round is work of its own");
    assert_eq!(build(1).pending_key(), build(2).pending_key(), "but one at a time");
    assert_eq!(build(1).pending_key().as_deref(), Some("rebuild:rev_1:s2:f1"));
    let minutes = |m: u64| Timestamp::from_millis(m * 60_000);
    assert_eq!(Rebuild::round_at(minutes(9)), Rebuild::round_at(minutes(0)));
    assert_eq!(Rebuild::round_at(minutes(10)), Rebuild::round_at(minutes(0)) + 1);
}

#[test]
fn keys_each_run_as_work_of_its_own_for_its_apps_server_alone() {
    let run = |id: &str| JobKind::Run {
        run: JobId::parse(id).unwrap(),
        project: crate::ProjectId::parse("prj_1").unwrap(),
        revision: crate::RevisionId::parse("rev_1").unwrap(),
        environment: crate::EnvTarget::Preview,
        command: crate::RunCommand::parse("node migrate.js").unwrap(),
        server: server("s2"),
    };
    assert_eq!(run("run_a").idempotency_key(), "run:run_a");
    assert_ne!(run("run_a").idempotency_key(), run("run_b").idempotency_key(), "the same command, run again");
    assert_eq!(run("run_a").pending_key(), None);
    assert_eq!(run("run_a").only_for(), Some(&server("s2")));
    assert_eq!(run("run_a").app(), (&crate::ProjectId::parse("prj_1").unwrap(), crate::EnvTarget::Preview));
    assert!(run("run_a").is_run());
    assert_eq!(run("run_a").name(), "run");
}

#[test]
fn says_how_a_job_ended_in_a_word_and_nothing_before_it_ends() {
    let mut job = Lease::new(1, 10);
    assert_eq!(job.outcome(), None, "queued");
    job.claim(&server("s1"), at(0), LEASE).unwrap();
    assert_eq!(job.outcome(), None, "running");
    let mut done = job.clone();
    done.finish(&server("s1"), at(5), Ok(())).unwrap();
    assert_eq!(done.outcome(), Some("succeeded"));
    let mut failed = job.clone();
    failed.finish(&server("s1"), at(5), Err("npm run build exited with 1".into())).unwrap();
    assert_eq!(failed.outcome(), Some("failed"));
    assert!(job.expire(at(31)));
    assert_eq!(job.outcome(), Some("stopped_responding"));
    let mut timed = Lease::new(1, 0);
    timed.claim(&server("s1"), at(0), LEASE).unwrap();
    assert_eq!(timed.renew(&server("s1"), at(1), LEASE), Err(LeaseError::TimeLimit));
    timed.finish(&server("s1"), at(1), Err(crate::RAN_TOO_LONG.into())).unwrap();
    assert_eq!(timed.outcome(), Some("timed_out"));
}

#[test]
fn puts_a_job_back_only_when_it_succeeded_and_may_be_tried_again() {
    let mut job = Lease::new(2, 10);
    assert_eq!(job.again(), Err(LeaseError::NotClaimable), "waiting already");
    job.claim(&server("s1"), at(0), LEASE).unwrap();
    assert_eq!(job.again(), Err(LeaseError::NotClaimable), "running");
    job.finish(&server("s1"), at(1), Ok(())).unwrap();
    job.again().unwrap();
    assert_eq!((&job.state, &job.ended_by), (&JobState::Queued, &None), "what it made is nobody's to keep");
    assert_eq!(
        job.finish(&server("s1"), at(2), Ok(())),
        Err(LeaseError::NotHolder),
        "its report is too late"
    );
    job.claim(&server("s2"), at(3), LEASE).unwrap();
    assert_eq!(job.attempts, 2);
    job.finish(&server("s2"), at(4), Ok(())).unwrap();
    job.again().unwrap();
    assert_eq!(job.state, JobState::Failed { reason: REPORT_LOST.to_owned() });
    assert_eq!(job.again(), Err(LeaseError::NotClaimable), "failed");
}

#[test]
fn never_hands_a_run_whose_server_went_quiet_to_another() {
    let mut job = Lease::new(crate::RUN_ATTEMPTS, 10);
    job.claim(&server("s1"), at(0), LEASE).unwrap();
    assert_eq!(
        job.claim(&server("s2"), at(31), LEASE),
        Err(LeaseError::NotClaimable),
        "the first may still run it"
    );
    assert!(job.expire(at(31)));
    assert!(matches!(job.state, JobState::Failed { .. }));
}

#[test]
fn a_job_is_its_servers_while_it_holds_it_and_for_a_day_once_it_succeeded() {
    let id = JobId::parse("run_1").unwrap();
    let kind = JobKind::Run {
        run: id.clone(),
        project: crate::ProjectId::parse("prj_1").unwrap(),
        revision: crate::RevisionId::parse("rev_1").unwrap(),
        environment: crate::EnvTarget::Preview,
        command: crate::RunCommand::parse("node migrate.js").unwrap(),
        server: server("s1"),
    };
    let mut job = Job { id, kind, lease: Lease::new(2, 10), created_at: at(0) };
    assert!(!job.is_by(&server("s1"), at(0)), "handed to nobody yet");
    job.lease.claim(&server("s1"), at(0), LEASE).unwrap();
    assert!(job.is_by(&server("s1"), at(29)));
    assert!(!job.is_by(&server("s2"), at(29)));
    assert!(!job.is_by(&server("s1"), at(30)), "its lease ran out");
    job.lease.claim(&server("s2"), at(31), LEASE).unwrap();
    let mut failed = job.clone();
    failed.lease.finish(&server("s2"), at(40), Err("no".into())).unwrap();
    assert!(!failed.is_by(&server("s2"), at(41)));
    job.lease.finish(&server("s2"), at(40), Ok(())).unwrap();
    assert!(job.is_by(&server("s2"), at(100)));
    assert!(!job.is_by(&server("s1"), at(100)), "it lost the job before it was done");
    assert!(!job.is_by(&server("s2"), at(24 * 60 * 60)));
}
