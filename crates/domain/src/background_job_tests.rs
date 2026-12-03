use std::time::Duration;

use super::*;
use crate::ids::BackgroundJobId;

fn at(seconds: u64) -> Timestamp {
    Timestamp::from_millis(seconds * 1_000)
}

fn server(id: &str) -> ServerId {
    ServerId::parse(id).unwrap()
}

#[test]
fn takes_a_path_an_app_routes_and_refuses_one_it_could_be_misread_as() {
    for path in ["/api/email", "/jobs/send?to=ada&n=1", "/caf%C3%A9", "/"] {
        assert_eq!(JobPath::parse(path).map(|p| p.as_str().to_owned()), Ok(path.to_owned()));
    }
    assert_eq!(JobPath::parse("api/email"), Err(JobInputError::PathNotAbsolute));
    assert_eq!(JobPath::parse("https://elsewhere.test/x"), Err(JobInputError::PathNotAbsolute));
    for path in ["//elsewhere.test/x", "/a b", "/a\nb", "/café", "/a#b", "/a\\b"] {
        assert_eq!(JobPath::parse(path), Err(JobInputError::PathCharacters), "{path:?}");
    }
    let long = format!("/{}", "a".repeat(MAX_PATH_BYTES));
    assert_eq!(JobPath::parse(&long), Err(JobInputError::PathTooLong));
}

#[test]
fn a_request_holds_its_payload_delay_and_attempts_to_their_limits() {
    let request = JobRequest::new("/api/email", "{}".to_owned(), None, None).unwrap();
    assert_eq!((request.delay, request.max_attempts), (Duration::ZERO, DEFAULT_ATTEMPTS));
    let big = "x".repeat(MAX_PAYLOAD_BYTES + 1);
    assert_eq!(JobRequest::new("/a", big, None, None), Err(JobInputError::PayloadTooLarge));
    assert!(JobRequest::new("/a", "x".repeat(MAX_PAYLOAD_BYTES), None, None).is_ok());
    let too_late = Some(MAX_DELAY + Duration::from_secs(1));
    assert_eq!(JobRequest::new("/a", String::new(), too_late, None), Err(JobInputError::DelayTooLong));
    for attempts in [0, MAX_ATTEMPTS + 1] {
        let refused = JobRequest::new("/a", String::new(), None, Some(attempts));
        assert_eq!(refused, Err(JobInputError::Attempts));
    }
}

#[test]
fn waits_until_it_is_due_then_one_server_delivers_it() {
    let request = JobRequest::new("/a", String::new(), Some(Duration::from_secs(60)), None).unwrap();
    let id = BackgroundJobId::parse("bgj_1").unwrap();
    let team = TeamId::parse("team_a").unwrap();
    let project = ProjectId::parse("prj_1").unwrap();
    let mut job = BackgroundJob::new(id, team, project, request, at(100));
    assert!(!job.delivery.claimable(at(159)));
    assert_eq!(job.delivery.claim(&server("srv_1"), at(159)), Err(DeliveryError::NotClaimable));
    assert_eq!(job.delivery.claim(&server("srv_1"), at(160)), Ok(1));
    assert_eq!(job.delivery.claim(&server("srv_2"), at(160)), Err(DeliveryError::NotClaimable));
    assert_eq!(
        job.delivery.state,
        DeliveryState::Delivering { server: server("srv_1"), until: at(160).plus(DELIVERY_LEASE) }
    );
    job.delivery.report(&server("srv_1"), 1, Outcome::Answered(204), at(161)).unwrap();
    assert_eq!(job.delivery.state, DeliveryState::Done { at: at(161) });
    assert_eq!(job.delivery.kept_until(), Some(at(161).plus(KEEP_DONE)));
}

#[test]
fn a_failure_waits_out_a_longer_backoff_each_time_and_the_last_makes_it_dead() {
    let mut delivery = Delivery::new(at(0), 3);
    let one = server("srv_1");
    delivery.claim(&one, at(0)).unwrap();
    delivery.report(&one, 1, Outcome::Answered(500), at(1)).unwrap();
    assert_eq!(delivery.state, DeliveryState::Waiting { due: at(11) });
    assert!(!delivery.claimable(at(10)));
    delivery.claim(&one, at(11)).unwrap();
    delivery.report(&one, 2, Outcome::Unanswered("connection refused".to_owned()), at(12)).unwrap();
    assert_eq!(delivery.state, DeliveryState::Waiting { due: at(72) });
    delivery.claim(&one, at(72)).unwrap();
    delivery.report(&one, 3, Outcome::Answered(302), at(73)).unwrap();
    assert_eq!(delivery.state, DeliveryState::Dead { at: at(73) });
    assert_eq!(delivery.last, Some(LastAnswer { at: at(73), attempt: 3, outcome: Outcome::Answered(302) }));
    assert!(!delivery.claimable(at(1_000_000)));
    assert_eq!(delivery.kept_until(), Some(at(73).plus(KEEP_DEAD)));
}

#[test]
fn the_backoff_grows_to_two_hours_and_stays_there() {
    let waits: Vec<u64> = (1..=7).map(|n| backoff(n).as_secs()).collect();
    assert_eq!(waits, [10, 60, 300, 1_800, 7_200, 7_200, 7_200]);
}

#[test]
fn takes_a_late_report_until_a_successor_holds_the_job_and_never_after() {
    let (one, two) = (server("srv_1"), server("srv_2"));
    let mut delivery = Delivery::new(at(0), 3);
    delivery.claim(&one, at(0)).unwrap();
    // Past its lease, with nobody handed the job since: the slow answer is taken.
    let late = at(0).plus(DELIVERY_LEASE).plus(Duration::from_secs(5));
    delivery.report(&one, 1, Outcome::Answered(200), late).unwrap();
    assert_eq!(delivery.state, DeliveryState::Done { at: late });

    let mut delivery = Delivery::new(at(0), 3);
    delivery.claim(&one, at(0)).unwrap();
    let ended = at(0).plus(DELIVERY_LEASE);
    assert!(!delivery.lapse(at(1)), "a lease still running does not lapse");
    assert!(delivery.lapse(ended));
    assert_eq!(delivery.state, DeliveryState::Waiting { due: ended.plus(backoff(1)) });
    let due = ended.plus(backoff(1));
    assert_eq!(delivery.claim(&two, due), Ok(2));
    // The first delivery answers after its successor was handed the job: dropped, either way.
    for outcome in [Outcome::Answered(200), Outcome::Answered(500)] {
        assert_eq!(delivery.report(&one, 1, outcome, due), Err(DeliveryError::NotHeld));
    }
    assert_eq!(delivery.report(&two, 1, Outcome::Answered(200), due), Err(DeliveryError::NotHeld));
    delivery.report(&two, 2, Outcome::Answered(200), due).unwrap();
    assert_eq!(delivery.state, DeliveryState::Done { at: due });
    assert_eq!(delivery.report(&two, 2, Outcome::Answered(500), due), Err(DeliveryError::NotHeld));
}

#[test]
fn the_last_attempt_lapsing_makes_it_dead() {
    let one = server("srv_1");
    let mut delivery = Delivery::new(at(0), 1);
    delivery.claim(&one, at(0)).unwrap();
    assert!(delivery.lapse(at(0).plus(DELIVERY_LEASE)));
    assert!(matches!(delivery.state, DeliveryState::Dead { .. }));
    let why = delivery.last.map(|last| last.outcome.describe()).unwrap_or_default();
    assert!(why.starts_with("no answer: the server sent no report"), "{why}");
}

#[test]
fn its_states_are_the_models() {
    const SPEC: &str = include_str!("../../../specs/tla/BackgroundJobs.tla");
    let line = SPEC
        .lines()
        .find(|l| l.trim_start().starts_with("/\\ state \\in {"))
        .expect("the model's TypeOK names its states");
    let listed = line.split('{').nth(1).and_then(|rest| rest.split('}').next()).unwrap_or_default();
    let mut spec: Vec<String> = listed.split(',').map(|s| s.trim().trim_matches('"').to_owned()).collect();
    let one = server("srv_1");
    let mut states = vec![DeliveryState::Waiting { due: at(0) }.word().to_owned()];
    let mut delivery = Delivery::new(at(0), 1);
    delivery.claim(&one, at(0)).unwrap();
    states.push(delivery.state.word().to_owned());
    let mut done = delivery.clone();
    done.report(&one, 1, Outcome::Answered(200), at(1)).unwrap();
    states.push(done.state.word().to_owned());
    delivery.report(&one, 1, Outcome::Answered(500), at(1)).unwrap();
    states.push(delivery.state.word().to_owned());
    spec.sort();
    states.sort();
    assert_eq!(spec, states);
}
