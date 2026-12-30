//! A call waits out the runtime service starting again, as it does when it moves to a new release, and an agent
//! whose service has gone for good is told so at once after the first wait.

use std::io::BufReader;
use std::os::unix::net::UnixListener;

use weft_testkit::TempDir;
use weft_testkit::time_that_ran::Limit;

use super::*;

/// Answers every request on `socket` with `answer`, for as long as the test runs. It listens once this returns, so no
/// call waits for it.
fn service_on(socket: &Path, answer: Answer) {
    // As the service does when it starts: the socket it left, which nothing listened on, goes first.
    drop(std::fs::remove_file(socket));
    let listener = UnixListener::bind(socket).unwrap();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let stream = stream.unwrap();
            let _: Request = service_wire::receive(BufReader::new(&stream)).unwrap();
            service_wire::send(&mut &stream, &answer).unwrap();
        }
    });
}

/// The calls the release before services knew, as far as this test makes them.
#[derive(Debug, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
enum Earlier {
    Processes,
    Start(Box<Spec>),
}

/// Read as a request it knows, the service would be started as an app with no command. The runtime service moves to the
/// agent's release while the agent runs on.
#[test]
fn a_service_of_an_earlier_release_runs_no_services_until_it_has_moved_to_this_one() {
    let dir = TempDir::new("runtime-client");
    let socket = dir.path().join("socket");
    let listener = UnixListener::bind(&socket).unwrap();
    let moved = std::sync::Arc::new(AtomicBool::new(false));
    let has_moved = std::sync::Arc::clone(&moved);
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let stream = stream.unwrap();
            let answer = if has_moved.load(Ordering::SeqCst) {
                let _: Request = service_wire::receive(BufReader::new(&stream)).unwrap();
                Answer::Done
            } else {
                match service_wire::receive(BufReader::new(&stream)) {
                    Ok(Earlier::Processes) => {
                        Answer::Processes(vec![("prj_a.rev_1.web".to_owned(), service_wire::Status::Running)])
                    }
                    Ok(Earlier::Start(app)) => {
                        assert_eq!(app.id, "prj_a.rev_1.web");
                        Answer::Done
                    }
                    // As `RuntimeService::answer` says it, in every release so far.
                    Err(e) => Answer::Failed(format!("cannot read the request: {e}")),
                }
            };
            service_wire::send(&mut &stream, &answer).unwrap();
        }
    });
    let runtime = ServiceRuntime::connect(&socket).unwrap();
    let service = weft_testkit::runtime::service("svc_1", dir.path());
    assert_eq!(service_wire::Spec::of(&service), None, "it is no app on the wire");
    let why = runtime.runs_services().unwrap_err();
    assert!(why.contains("earlier release") && why.contains("runs no services"), "{why}");
    let refused = runtime.start(&service).unwrap_err().to_string();
    assert!(refused.contains("svc_1") && refused.contains(&why), "{refused}");
    // Its apps are as they were.
    assert_eq!(runtime.processes().unwrap(), [("prj_a.rev_1.web".to_owned(), ProcessStatus::Running)]);
    let app = ProcessSpec { id: "prj_a.rev_1.web".to_owned(), service: None, ..service.clone() };
    runtime.start(&app).unwrap();

    moved.store(true, Ordering::SeqCst);
    assert_eq!(runtime.runs_services(), Ok(()));
    assert!(runtime.start(&service).is_ok());
}

/// What the runtime service says of itself, or of one service, is told as it is.
#[test]
fn a_service_that_cannot_run_services_says_why_in_its_own_words() {
    let dir = TempDir::new("runtime-client");
    let socket = dir.path().join("socket");
    let runtime = ServiceRuntime::on(socket.clone(), Duration::from_secs(10));
    let why = "unknown variant `x`, which the image said";
    service_on(&socket, Answer::Failed(why.to_owned()));
    assert_eq!(runtime.runs_services(), Err(why.to_owned()));
}

/// A server's agent and its runtime service move to a release apart. What an agent of the release before wrote, and an
/// answer it read.
#[test]
fn a_request_of_an_earlier_agent_is_read_as_before() {
    let line = br#"{"start":{"id":"prj_a.rev_1.web","command":"serve","build":"/b/prj_a/rev_1","dir":"/b/prj_a/rev_1/web","env":[["PORT","20001"]],"limits":{"memory_mb":512,"cpu_millis":1000,"pids":1024},"toolchain":["/t/node"]}}"#;
    let asked: Request = service_wire::receive(&[&line[..], b"\n"].concat()[..]).unwrap();
    let Request::Start(app) = asked else { panic!("read as something else: {asked:?}") };
    let app = app.process();
    assert_eq!((app.id.as_str(), app.command.as_str()), ("prj_a.rev_1.web", "serve"));
    assert_eq!((app.build, app.dir), ("/b/prj_a/rev_1".into(), "/b/prj_a/rev_1/web".into()));
    assert_eq!((app.env, app.toolchain), (vec![("PORT".into(), "20001".into())], vec!["/t/node".into()]));
    assert_eq!(app.limits, AppLimits { memory_mb: 512, cpu_millis: 1000, pids: 1024 });
    assert_eq!((app.image, app.calls, app.service), (None, None, None));
    for (line, request) in [
        (&b"\"processes\"\n"[..], Request::Processes),
        (b"\"snapshots\"\n", Request::Snapshots),
        (b"{\"stop\":\"prj_a.rev_1.web\"}\n", Request::Stop("prj_a.rev_1.web".to_owned())),
    ] {
        assert_eq!(service_wire::receive::<Request>(line).unwrap(), request);
    }
}

#[test]
fn a_call_waits_for_the_service_to_answer_again_while_it_restarts() {
    let dir = TempDir::new("runtime-client");
    let socket = dir.path().join("socket");
    // A socket nothing listens on, as the service leaves it when it exits.
    drop(UnixListener::bind(&socket).unwrap());
    // The call never gives up by itself, as it would by the clock, a halt or not: the limit is the test's.
    let runtime = ServiceRuntime::on(socket.clone(), Duration::MAX);
    let started = Instant::now();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(600));
        service_on(&socket, Answer::Done);
    });
    let (tell, told) = std::sync::mpsc::channel();
    std::thread::spawn(move || tell.send(runtime.stop("prj_a.rev_1.web").map_err(|e| e.to_string())));
    assert_eq!(Limit::of(Duration::from_secs(10)).recv(&told), Ok(Ok(())));
    // ast-grep-ignore: test-limit-counts-a-halt (a real time: the call waits by the clock, a halt or not)
    let waited = started.elapsed() >= Duration::from_millis(500);
    assert!(waited, "it waited for the service: {:?}", started.elapsed());
}

/// Its containers outlive it: an agent told nothing runs would take every app out of service and start them all again.
#[test]
fn a_service_that_does_not_say_what_runs_is_never_one_that_runs_nothing() {
    let dir = TempDir::new("runtime-client");
    let socket = dir.path().join("socket");
    let runtime = ServiceRuntime::on(socket.clone(), Duration::ZERO);
    let away = runtime.processes().unwrap_err().to_string();
    assert!(away.starts_with("could not tell what runs here") && away.contains("did not answer"), "{away}");
    service_on(&socket, Answer::Failed("runc: cannot allocate memory".to_owned()));
    let limit = Limit::of(Duration::from_secs(5));
    while runtime.processes().unwrap_err().to_string().contains("did not answer") {
        assert!(!limit.is_over(), "never answered");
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
    // ast-grep-ignore: test-limit-counts-a-halt (a real time: the call waits by the clock, a halt or not)
    let waited = started.elapsed() >= Duration::from_millis(500);
    assert!(waited, "{:?}", started.elapsed());
    assert!(runtime.down.load(Ordering::Relaxed));
    // One that would wait a minute: far less than that is no wait at all, however busy this machine is.
    let mut patient = ServiceRuntime::on(socket.clone(), Duration::from_secs(60));
    patient.down = AtomicBool::new(true);
    let limit = Limit::of(Duration::from_secs(30));
    assert!(patient.stop("prj_a.rev_1.web").is_err());
    assert!(!limit.is_over(), "failed at once: {:?}", limit.ran());
    // Back, it is waited for again.
    service_on(&socket, Answer::Done);
    let limit = Limit::of(Duration::from_secs(5));
    while runtime.stop("prj_a.rev_1.web").is_err() {
        assert!(!limit.is_over(), "never answered once back");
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
    service_on(&socket, Answer::Failed(refusal.to_owned()));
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
    service_on(&socket, service_wire::held_to(Some(held)));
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
