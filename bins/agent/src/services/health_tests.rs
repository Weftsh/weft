use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::mpsc::{Receiver, channel};
use std::time::Instant;

use weft_adapter_fakes::MemoryRuntime;

use super::*;

const ID: &str = "service/svc_1";
/// The limit of one look, and what a busy machine may add to it. The services below go on for far longer.
const IN_TIME: Duration = Duration::from_secs(5);
const FAR_LONGER: Duration = Duration::from_secs(20);

/// A port on the loopback that takes every connection, reads the request's head and does `answer`; and the first line
/// of each request.
fn service(answer: impl Fn(TcpStream) + Send + 'static) -> (u16, Receiver<String>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let (saw, seen) = channel();
    std::thread::spawn(move || {
        for stream in listener.incoming().filter_map(Result::ok) {
            let head: Vec<String> =
                BufReader::new(&stream).lines().map_while(Result::ok).take_while(|l| !l.is_empty()).collect();
            let _ = saw.send(head.first().cloned().unwrap_or_default());
            answer(stream);
        }
    });
    (port, seen)
}

/// Writes `piece` again and again, `pause` apart, until nobody reads it or the test is long over.
fn on_and_on(mut stream: &TcpStream, piece: &[u8], pause: Duration) {
    let started = Instant::now();
    while started.elapsed() < FAR_LONGER && stream.write_all(piece).is_ok() {
        std::thread::sleep(pause);
    }
}

fn runtime(deaf: &[&str]) -> MemoryRuntime {
    let runtime = MemoryRuntime::default();
    runtime.all_listen_but(deaf);
    runtime
}

fn http(path: &str) -> ServiceCheck {
    ServiceCheck::Http { port: 7700, path: path.to_owned() }
}

/// What a look at a service that answers with `answer` says, and that it said so in time.
fn asked(answer: impl Fn(TcpStream) + Send + 'static) -> Result<(), &'static str> {
    let (port, _seen) = service(answer);
    let started = Instant::now();
    let said = look(&runtime(&[]), ID, &http("/health"), port);
    assert!(started.elapsed() < IN_TIME, "{said:?} after {:?}", started.elapsed());
    said
}

fn answering(status: &'static str) -> Result<(), &'static str> {
    asked(move |mut stream| {
        let _ = write!(stream, "HTTP/1.1 {status}\r\ncontent-length: 6\r\n\r\nsecret");
    })
}

/// What joins the two networks takes a connection to the port, whatever listens inside.
#[test]
fn over_tcp_the_runtime_says_whether_it_listens_and_not_a_connection() {
    let joins = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = joins.local_addr().unwrap().port();
    assert!(TcpStream::connect(("127.0.0.1", port)).is_ok());
    let tcp = ServiceCheck::Tcp { port: 5432 };
    assert_eq!(look(&runtime(&[ID]), ID, &tcp, port), Err(DEAF));
    assert_eq!(look(&runtime(&[]), ID, &tcp, port), Ok(()));
}

#[test]
fn a_runtime_that_cannot_say_is_a_no() {
    let (port, _seen) = service(|mut stream| {
        let _ = stream.write_all(b"HTTP/1.1 200 OK\r\ncontent-length: 0\r\n\r\n");
    });
    for check in [ServiceCheck::Tcp { port: 5432 }, http("/health")] {
        assert_eq!(look(&MemoryRuntime::default(), ID, &check, port), Err(CANNOT_SAY), "{check:?}");
    }
}

/// The port of a service that has stopped may since be another program's.
#[test]
fn over_http_nothing_is_asked_when_the_runtime_says_nothing_listens() {
    let (port, seen) = service(|mut stream| {
        let _ = stream.write_all(b"HTTP/1.1 200 OK\r\ncontent-length: 0\r\n\r\n");
    });
    assert_eq!(look(&runtime(&[ID]), ID, &http("/health"), port), Err(DEAF));
    assert!(seen.try_recv().is_err(), "another program was asked");
}

#[test]
fn a_check_this_release_does_not_know_is_a_no() {
    assert_eq!(look(&runtime(&[]), ID, &ServiceCheck::Unknown, 1), Err(UNKNOWN));
}

#[test]
fn over_http_only_a_2xx_is_a_yes_and_nothing_it_sent_is_repeated() {
    for status in ["200 OK", "204 No Content", "299 Fine"] {
        assert_eq!(answering(status), Ok(()), "{status}");
    }
    for status in ["300 secret", "304 secret", "404 secret", "500 secret", "503 secret"] {
        assert_eq!(answering(status), Err(NOT_2XX), "{status}");
    }
    let no_http = asked(|mut stream| {
        let _ = stream.write_all(b"-ERR secret\r\n\r\n");
    });
    assert_eq!(no_http, Err(NO_ANSWER));
}

#[test]
fn over_http_it_asks_for_the_templates_path_and_follows_no_redirect() {
    let (elsewhere, followed) = service(|mut stream| {
        let _ = stream.write_all(b"HTTP/1.1 200 OK\r\ncontent-length: 0\r\n\r\n");
    });
    let (port, seen) = service(move |mut stream| {
        let _ = write!(
            stream,
            "HTTP/1.1 302 Found\r\nlocation: http://127.0.0.1:{elsewhere}/\r\ncontent-length: 0\r\n\r\n"
        );
    });
    assert_eq!(look(&runtime(&[]), ID, &http("/health?full=1"), port), Err(NOT_2XX));
    assert_eq!(seen.try_recv().unwrap(), "GET /health?full=1 HTTP/1.1");
    assert!(followed.try_recv().is_err(), "the redirect was followed");
}

/// `http://127.0.0.1:7700@elsewhere/` names another host.
#[test]
fn a_path_that_would_name_another_host_is_not_asked() {
    let (elsewhere, seen) = service(|mut stream| {
        let _ = stream.write_all(b"HTTP/1.1 200 OK\r\ncontent-length: 0\r\n\r\n");
    });
    let path = format!("@127.0.0.1:{elsewhere}/");
    assert_eq!(look(&runtime(&[]), ID, &http(&path), 1), Err(NO_PATH));
    assert!(seen.try_recv().is_err(), "another host was asked");
}

#[test]
fn a_port_nothing_listens_on_is_a_no() {
    let closed = weft_testkit::closed_port();
    assert_eq!(look(&runtime(&[]), ID, &http("/"), closed.address().port()), Err(NO_ANSWER));
}

#[test]
fn one_that_takes_the_connection_and_says_nothing_is_a_no_in_time() {
    assert_eq!(asked(|_stream| std::thread::sleep(FAR_LONGER)), Err(TOO_SLOW));
}

#[test]
fn one_that_sends_a_byte_at_a_time_is_a_no_in_time() {
    let said = asked(|mut stream| {
        let _ = stream.write_all(b"HTTP/1.1 200 OK\r\nx-slow: ");
        on_and_on(&stream, b"a", Duration::from_millis(50));
    });
    assert_eq!(said, Err(TOO_SLOW));
}

#[test]
fn one_whose_headers_never_end_is_a_no_in_time() {
    let said = asked(|mut stream| {
        let _ = stream.write_all(b"HTTP/1.1 200 OK\r\n");
        on_and_on(&stream, &b"x-more: secret\r\n".repeat(64), Duration::ZERO);
    });
    assert!(matches!(said, Err(NO_ANSWER | TOO_SLOW)), "{said:?}");
}

/// The status is all it wants: it hangs up on what follows, which the service then can no longer send.
#[test]
fn one_whose_body_never_ends_is_told_by_its_status_and_hung_up_on() {
    let (hung_up, over) = channel();
    let said = asked(move |mut stream| {
        let _ = stream.write_all(b"HTTP/1.1 200 OK\r\n\r\n");
        on_and_on(&stream, &[b'a'; 1024], Duration::ZERO);
        let _ = hung_up.send(());
    });
    assert_eq!(said, Ok(()));
    over.recv_timeout(IN_TIME).expect("it went on reading what the service sent");
}
