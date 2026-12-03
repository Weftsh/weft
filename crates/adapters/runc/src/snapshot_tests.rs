//! Snapshots of real containers, with CRIU. They run where CRIU can save another user's process (root with the
//! capabilities it needs, CRIU installed), as CI always does; `cargo xtask` leaves them out, loudly, where it
//! cannot (this cloud sandbox's root lacks `CAP_SYS_RESOURCE`).

use std::collections::hash_map::RandomState;
use std::hash::BuildHasher;
use std::io::{Read, Write};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::time::{Duration, Instant};

use weft_domain::{AppLimits, EnvTarget};
use weft_ports::{ProcessSpec, ProcessStatus, Runtime};

use crate::runtime::tests::{Fixture, build, eventually, fixture, memory_limit, spec};

/// An app that counts, in memory, the requests it has answered, and answers with the count.
const COUNTER: &str = "\
import http.server, os
count = 0
class Count(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        global count
        count += 1
        body = str(count).encode()
        self.send_response(200)
        self.send_header('Content-Length', str(len(body)))
        self.end_headers()
        self.wfile.write(body)
http.server.HTTPServer(('127.0.0.1', int(os.environ['PORT'])), Count).serve_forever()
";

/// The same in Node, whose libuv asks the kernel for an io_uring, which CRIU cannot save.
const NODE_COUNTER: &str = "\
let count = 0;
require('http').createServer((req, res) => res.end(String(++count))).listen(process.env.PORT, '127.0.0.1');
";

/// The counter, on a port nothing listens on, below the kernel's ephemeral range so no test's `bind(0)` takes it.
fn counter(fixture: &Fixture) -> (ProcessSpec, u16) {
    app(fixture, "count.py", COUNTER, "exec python3 count.py")
}

fn app(fixture: &Fixture, file: &str, source: &str, command: &str) -> (ProcessSpec, u16) {
    let build = build(fixture, "rev_1");
    std::fs::write(build.join(file), source).unwrap();
    let random = RandomState::new();
    let port = (0..100)
        .map(|n| 20_000 + u16::try_from(random.hash_one(n) % 10_000).unwrap())
        .find(|port| TcpListener::bind((Ipv4Addr::LOCALHOST, *port)).is_ok())
        .unwrap();
    let mut spec = spec("prj_1.rev_1.web", command, &build);
    spec.env.push(("PORT".to_owned(), port.to_string()));
    (spec, port)
}

fn listening(port: u16) -> bool {
    TcpStream::connect((Ipv4Addr::LOCALHOST, port)).is_ok()
}

/// What the counter answers.
fn ask(port: u16) -> String {
    let mut stream = TcpStream::connect((Ipv4Addr::LOCALHOST, port)).unwrap();
    stream.write_all(b"GET / HTTP/1.0\r\n\r\n").unwrap();
    let mut answer = String::new();
    stream.read_to_string(&mut answer).unwrap();
    answer.rsplit("\r\n\r\n").next().unwrap_or_default().to_owned()
}

fn image(fixture: &Fixture) -> std::path::PathBuf {
    fixture.dir.path().join("snapshots/prj_1.rev_1.web")
}

#[test]
fn takes_an_app_up_again_where_it_was() {
    let fixture = fixture();
    let runtime = fixture.runtime();
    assert_eq!(runtime.snapshots(), Ok(()), "CRIU cannot snapshot here");
    let (spec, port) = counter(&fixture);
    runtime.start(&spec).unwrap();
    eventually(|| listening(port));
    assert_eq!((ask(port), ask(port)), ("1".to_owned(), "2".to_owned()));

    runtime.checkpoint(&spec.id, &image(&fixture)).unwrap();
    assert!(runtime.processes().is_empty(), "a snapshotted app is not running");
    assert!(!listening(port), "nothing answers while it is frozen");

    let started = Instant::now();
    runtime.restore(&spec, &image(&fixture)).unwrap();
    let took = started.elapsed();
    assert_eq!(runtime.processes(), [(spec.id.clone(), ProcessStatus::Running)]);
    assert_eq!(ask(port), "3", "it lost what it had in memory");
    assert!(took < Duration::from_secs(2), "restored in {took:?}, past the PRD's two seconds");
    let said = runtime.read_output(&spec.id, 0).0;
    assert_eq!(said.matches("\"GET / HTTP/1.0\" 200").count(), 3, "its output goes on in one file: {said}");
}

#[test]
fn takes_a_node_app_up_again_where_it_was() {
    let fixture = fixture();
    let runtime = fixture.runtime();
    let (spec, port) = app(&fixture, "count.js", NODE_COUNTER, "exec node count.js");
    runtime.start(&spec).unwrap();
    eventually(|| listening(port));
    assert_eq!((ask(port), ask(port)), ("1".to_owned(), "2".to_owned()));
    runtime.checkpoint(&spec.id, &image(&fixture)).unwrap();
    runtime.restore(&spec, &image(&fixture)).unwrap();
    assert_eq!(ask(port), "3", "it lost what it had in memory");
}

#[test]
fn holds_a_restored_app_to_its_limits_as_they_are_now() {
    let fixture = fixture();
    let runtime = fixture.runtime();
    let (spec, port) = counter(&fixture);
    runtime.start(&spec).unwrap();
    eventually(|| listening(port));
    assert_eq!(memory_limit(&fixture, &spec.id), Some(256 * 1024 * 1024));
    runtime.checkpoint(&spec.id, &image(&fixture)).unwrap();
    // Promoted to production while it was frozen.
    let production = ProcessSpec { limits: AppLimits::for_environment(EnvTarget::Production), ..spec };
    runtime.restore(&production, &image(&fixture)).unwrap();
    assert_eq!(memory_limit(&fixture, &production.id), Some(512 * 1024 * 1024));
    assert_eq!(ask(port), "1");
}

#[test]
fn restores_nothing_where_its_port_was_taken_meanwhile() {
    let fixture = fixture();
    let runtime = fixture.runtime();
    let (spec, port) = counter(&fixture);
    runtime.start(&spec).unwrap();
    eventually(|| listening(port));
    runtime.checkpoint(&spec.id, &image(&fixture)).unwrap();
    let taken = TcpListener::bind((Ipv4Addr::LOCALHOST, port)).unwrap();
    let error = runtime.restore(&spec, &image(&fixture)).unwrap_err().to_string();
    assert!(error.starts_with("could not restore `prj_1.rev_1.web`"), "{error}");
    assert!(runtime.processes().is_empty(), "something runs after a failed restore");
    drop(taken);
    // Started afresh instead, as the agent does.
    runtime.start(&spec).unwrap();
    eventually(|| listening(port));
    assert_eq!(ask(port), "1");
}
