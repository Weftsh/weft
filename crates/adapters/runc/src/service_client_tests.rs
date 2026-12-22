//! A call waits out the runtime service starting again, as it does when it moves to a new release, and an agent
//! whose service has gone for good is told so at once after the first wait.

use std::io::BufReader;
use std::os::unix::net::UnixListener;

use weft_testkit::TempDir;

use super::*;

/// Answers every request on `socket` with `answer`, from `after` on, for as long as the test runs.
fn service_from(socket: &Path, after: Duration, answer: Answer) {
    let socket = socket.to_path_buf();
    std::thread::spawn(move || {
        std::thread::sleep(after);
        // As the service does when it starts: the socket it left, which nothing listened on, goes first.
        drop(std::fs::remove_file(&socket));
        let listener = UnixListener::bind(&socket).unwrap();
        for stream in listener.incoming() {
            let stream = stream.unwrap();
            let _: Request = service_wire::receive(BufReader::new(&stream)).unwrap();
            service_wire::send(&mut &stream, &answer).unwrap();
        }
    });
}

#[test]
fn a_call_waits_for_the_service_to_answer_again_while_it_restarts() {
    let dir = TempDir::new("runtime-client");
    let socket = dir.path().join("socket");
    // A socket nothing listens on, as the service leaves it when it exits.
    drop(UnixListener::bind(&socket).unwrap());
    let runtime = ServiceRuntime::on(socket.clone(), Duration::from_secs(10));
    service_from(&socket, Duration::from_millis(600), Answer::Done);
    let started = Instant::now();
    assert_eq!(runtime.stop("prj_a.rev_1.web").map_err(|e| e.to_string()), Ok(()));
    assert!(
        started.elapsed() >= Duration::from_millis(500),
        "it waited for the service: {:?}",
        started.elapsed()
    );
}

/// Its containers outlive it: an agent told nothing runs would take every app out of service and start them all again.
#[test]
fn a_service_that_does_not_say_what_runs_is_never_one_that_runs_nothing() {
    let dir = TempDir::new("runtime-client");
    let socket = dir.path().join("socket");
    let runtime = ServiceRuntime::on(socket.clone(), Duration::ZERO);
    let away = runtime.processes().unwrap_err().to_string();
    assert!(away.starts_with("could not tell what runs here") && away.contains("did not answer"), "{away}");
    service_from(&socket, Duration::ZERO, Answer::Failed("runc: cannot allocate memory".to_owned()));
    let back = Instant::now();
    while runtime.processes().unwrap_err().to_string().contains("did not answer") {
        assert!(back.elapsed() < Duration::from_secs(5), "never answered");
        std::thread::sleep(Duration::from_millis(10));
    }
    let failed = runtime.processes().unwrap_err().to_string();
    assert!(failed.contains("cannot allocate memory"), "{failed}");
}

#[test]
fn a_call_to_a_service_that_never_comes_back_fails_and_the_next_fails_at_once() {
    let dir = TempDir::new("runtime-client");
    let socket = dir.path().join("socket");
    drop(UnixListener::bind(&socket).unwrap());
    let runtime = ServiceRuntime::on(socket.clone(), Duration::from_millis(500));
    let started = Instant::now();
    let refused = runtime.stop("prj_a.rev_1.web").unwrap_err().to_string();
    assert!(refused.contains("did not answer"), "{refused}");
    assert!(started.elapsed() >= Duration::from_millis(500), "{:?}", started.elapsed());
    let again = Instant::now();
    assert!(runtime.stop("prj_a.rev_1.web").is_err());
    assert!(again.elapsed() < Duration::from_millis(400), "failed at once: {:?}", again.elapsed());
    // Back, it is waited for again.
    service_from(&socket, Duration::ZERO, Answer::Done);
    let back = Instant::now();
    while runtime.stop("prj_a.rev_1.web").is_err() {
        assert!(back.elapsed() < Duration::from_secs(5), "never answered once back");
        std::thread::sleep(Duration::from_millis(50));
    }
    assert!(!runtime.down.load(Ordering::Relaxed));
}

#[test]
fn a_process_asked_for_shows_the_names_of_its_variables_alone() {
    let process = ProcessSpec {
        id: "prj_1.rev_1.web".to_owned(),
        command: "npm start".to_owned(),
        build: "/b/rev".into(),
        dir: "/b/rev".into(),
        env: vec![("DATABASE_URL".to_owned(), "postgres://let-me-in".to_owned())],
        limits: weft_domain::AppLimits { memory_mb: 1, cpu_millis: 1, pids: 1 },
        image: None,
        toolchain: Vec::new(),
        calls: None,
    };
    let shown = format!("{:?}", Request::Start(Spec::of(&process).unwrap()));
    assert!(shown.contains("DATABASE_URL") && !shown.contains("let-me-in"), "{shown}");
}
