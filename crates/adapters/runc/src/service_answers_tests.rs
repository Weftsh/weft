//! The service answers only the agent's user: anyone else is told why, and only once what they sent has been read.

use weft_testkit::time_that_ran::Limit;

use super::*;

#[test]
fn answers_only_the_agents_user() {
    // This test runs as root: a service for another user refuses it, and one for root answers.
    let fixture = Fixture::new(AGENT);
    let socket = fixture.dir.path().join("runtime.sock");
    // A socket left by the service before this one refuses until this one takes its place, as this one's does between
    // its `bind` and its `listen` (where a full gates run once caught the test).
    drop(std::os::unix::net::UnixListener::bind(&socket).unwrap());
    let service = Arc::clone(fixture.service.as_ref().unwrap());
    let path = socket.clone();
    std::thread::spawn(move || service.serve(&path));
    let limit = Limit::of(Duration::from_secs(5));
    let said = loop {
        match ServiceRuntime::connect(&socket) {
            Ok(_) => panic!("answered root, not the agent's user"),
            // Nothing listens there yet: the agent's own calls wait through both (`not_listening`).
            Err(e)
                if matches!(
                    e.kind(),
                    std::io::ErrorKind::NotFound | std::io::ErrorKind::ConnectionRefused
                ) && !limit.is_over() =>
            {
                std::thread::sleep(Duration::from_millis(20));
            }
            Err(e) => break e.to_string(),
        }
    };
    assert!(said.contains("answers only the agent's user"), "{said}");
}

/// A refusal sent with the request still unread closes the connection under an asker still writing it, who then sees
/// a broken pipe in place of why (CI's run of `8d4cf37`): the service reads what it was sent before it refuses.
#[test]
fn reads_the_request_of_one_it_refuses_before_it_says_why() {
    let fixture = Fixture::new(AGENT);
    let (mut ours, theirs) = UnixStream::pair().unwrap();
    service_wire::send(&mut ours, &Request::Processes).unwrap();
    ours.shutdown(std::net::Shutdown::Write).unwrap();
    fixture.service().answer(&theirs);
    theirs.set_nonblocking(true).unwrap();
    let mut left = Vec::new();
    let unread = std::io::Read::read_to_end(&mut &theirs, &mut left);
    assert!(
        unread.is_ok() && left.is_empty(),
        "the request was left unread: {unread:?}, {} bytes",
        left.len()
    );
    let answer: Answer = service_wire::receive(BufReader::new(&ours)).unwrap();
    assert!(
        matches!(&answer, Answer::Failed(why) if why.contains("answers only the agent's user")),
        "{answer:?}"
    );
}

/// An agent of a later release asks what this one cannot read: it is told so, and its next call is answered.
#[test]
fn refuses_a_request_it_does_not_know_and_answers_the_next() {
    let fixture = Fixture::new(0);
    let ask = |request: &serde_json::Value| -> Answer {
        let (mut ours, theirs) = UnixStream::pair().unwrap();
        service_wire::send(&mut ours, request).unwrap();
        fixture.service().answer(&theirs);
        service_wire::receive(BufReader::new(&ours)).unwrap()
    };
    refused(ask(&serde_json::json!({ "of_a_later_release": "prj_1.rev_1.web" })), "cannot read the request");
    assert_eq!(ask(&serde_json::json!({ "held_to": "prj_1.rev_1.web" })), Answer::HeldTo(None));
}
