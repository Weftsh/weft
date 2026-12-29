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

/// Dropped on the way, the service would be started as an app with no command.
#[test]
fn a_service_of_a_teams_is_refused_by_name_and_never_sent_without_what_makes_it_one() {
    let dir = TempDir::new("runtime-client");
    let service = weft_testkit::runtime::service("svc_1", dir.path());
    assert_eq!(service_wire::Spec::of(&service), None);
    // Nothing listens on the socket: what is said is said before anything is asked.
    let runtime = ServiceRuntime::on(dir.path().join("socket"), Duration::ZERO);
    let refused = runtime.start(&service).unwrap_err().to_string();
    assert!(refused.contains("svc_1") && refused.contains("no services"), "{refused}");
    assert!(!refused.contains("an app from an image"), "{refused}");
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
    assert!(runtime.down.load(Ordering::Relaxed));
    // One that would wait a minute: far less than that is no wait at all, however busy this machine is.
    let mut patient = ServiceRuntime::on(socket.clone(), Duration::from_secs(60));
    patient.down = AtomicBool::new(true);
    let again = Instant::now();
    assert!(patient.stop("prj_a.rev_1.web").is_err());
    assert!(again.elapsed() < Duration::from_secs(30), "failed at once: {:?}", again.elapsed());
    // Back, it is waited for again.
    service_from(&socket, Duration::ZERO, Answer::Done);
    let back = Instant::now();
    while runtime.stop("prj_a.rev_1.web").is_err() {
        assert!(back.elapsed() < Duration::from_secs(5), "never answered once back");
        std::thread::sleep(Duration::from_millis(50));
    }
    assert!(!runtime.down.load(Ordering::Relaxed));
}

/// The agent and the service may be of different releases while a server is upgraded. A service from before stops for
/// memory were told of cannot read the call, and refuses it.
#[test]
fn a_service_of_an_earlier_release_says_nothing_of_stops_for_memory() {
    let dir = TempDir::new("runtime-client");
    let socket = dir.path().join("socket");
    let runtime = ServiceRuntime::on(socket.clone(), Duration::from_secs(10));
    let refusal = "cannot read the request: unknown variant `memory_stops`";
    service_from(&socket, Duration::ZERO, Answer::Failed(refusal.to_owned()));
    assert_eq!(runtime.memory_stops("prj_a.rev_1.web"), None, "never that there were none");
}

/// An agent from before them asks for what a process used and reads the two numbers it always did.
#[test]
fn an_agent_of_an_earlier_release_reads_what_a_process_used_as_before() {
    let asked: Request = service_wire::receive(&b"{\"usage\":\"prj_a.rev_1.web\"}\n"[..]).unwrap();
    assert_eq!(asked, Request::Usage("prj_a.rev_1.web".to_owned()));
    let mut answered = Vec::new();
    let used = service_wire::usage(Some(Usage { cpu_ms: 40, memory_mb: 12 }));
    service_wire::send(&mut answered, &used).unwrap();
    assert_eq!(String::from_utf8(answered).unwrap(), "{\"usage\":[40,12]}\n");
}

/// Half an answer is none: a stop is never told of without knowing whose memory ran out.
#[test]
fn stops_for_memory_without_one_of_their_numbers_are_not_read() {
    let whole = b"{\"memory_stops\":{\"stopped\":1,\"at_limit\":1,\"limit_mb\":512}}\n";
    let told = MemoryStops { stopped: 1, at_limit: 1, limit_mb: 512 };
    let read: Answer = service_wire::receive(&whole[..]).unwrap();
    assert_eq!(read, service_wire::memory_stops(Some(told)));
    let half = b"{\"memory_stops\":{\"stopped\":1,\"limit_mb\":512}}\n";
    assert!(service_wire::receive::<Answer>(&half[..]).is_err());
}

/// The service of the release before: it reads the calls it knows, and refuses this one as it does any it cannot read.
#[test]
fn a_service_that_cannot_be_asked_what_a_process_is_held_to_says_nothing_and_answers_the_next_call() {
    let dir = TempDir::new("runtime-client");
    let socket = dir.path().join("socket");
    let listener = UnixListener::bind(&socket).unwrap();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let stream = stream.unwrap();
            let asked: serde_json::Value = service_wire::receive(BufReader::new(&stream)).unwrap();
            let answer = if asked.get("usage").is_some() {
                service_wire::usage(Some(Usage { cpu_ms: 40, memory_mb: 12 }))
            } else {
                Answer::Failed("cannot read the request: unknown variant `held_to`".to_owned())
            };
            service_wire::send(&mut &stream, &answer).unwrap();
        }
    });
    let runtime = ServiceRuntime::on(socket, Duration::from_secs(10));
    assert_eq!(runtime.held_to("prj_a.rev_1.web"), None);
    assert_eq!(runtime.usage("prj_a.rev_1.web"), Some(Usage { cpu_ms: 40, memory_mb: 12 }));
}

#[test]
fn reads_what_a_process_is_held_to_as_the_service_says_it() {
    let dir = TempDir::new("runtime-client");
    let socket = dir.path().join("socket");
    let limits = AppLimits { memory_mb: 512, cpu_millis: 1000, pids: 1024 };
    let held = HeldTo { limits, used_mb: 240 };
    service_from(&socket, Duration::ZERO, service_wire::held_to(Some(held)));
    let runtime = ServiceRuntime::on(socket, Duration::from_secs(10));
    assert_eq!(runtime.held_to("prj_a.rev_1.web"), Some(held));
}

#[test]
fn waits_for_a_command_in_a_service_to_its_own_limit_and_for_nothing_else_as_long() {
    let dir = TempDir::new("runtime-client");
    let socket = dir.path().join("socket");
    let listener = UnixListener::bind(&socket).unwrap();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let stream = stream.unwrap();
            let asked: Request = service_wire::receive(BufReader::new(&stream)).unwrap();
            std::thread::sleep(Duration::from_millis(600));
            let answer = match asked {
                Request::RunIn { id, words, limit_ms: 30_000 }
                    if id == "svc_1" && words == ["pg_dump", "-Fc"] =>
                {
                    Answer::Ran { code: Some(3), timed_out: false, output_tail: "no such role".to_owned() }
                }
                _ => Answer::Done,
            };
            drop(service_wire::send(&mut &stream, &answer));
        }
    });
    let mut runtime = ServiceRuntime::on(socket, Duration::ZERO);
    runtime.wait = Duration::from_millis(100);
    let words = ["pg_dump", "-Fc"].map(str::to_owned);
    let ended = runtime.run_in("svc_1", &words, Duration::from_secs(30)).unwrap();
    assert_eq!(
        (ended.succeeded, ended.exit_code, ended.output_tail.as_str()),
        (false, Some(3), "no such role")
    );
    assert!(runtime.stop("svc_1").unwrap_err().to_string().contains("did not answer"));
}
