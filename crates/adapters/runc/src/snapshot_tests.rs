//! Snapshots of real containers, with CRIU. They run where CRIU can save another user's process (root with the
//! capabilities it needs, CRIU installed), as CI always does; `cargo xtask` leaves them out, loudly, where it
//! cannot (this cloud sandbox's root lacks `CAP_SYS_RESOURCE`).

use std::io::{Read, Write};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::process::Command;
use std::time::{Duration, Instant};

use weft_domain::{AppLimits, EnvTarget};
use weft_ports::{ProcessSpec, ProcessStatus, Runtime};

use crate::image::tests::start_on_one_of;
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

/// Put before the counter: a guard region in the app's memory, as glibc from 2.42 puts at the foot of every thread's
/// stack (`MADV_GUARD_INSTALL`, `linux/mman.h`), and a line saying whether the kernel made it.
const GUARDED: &str = "\
import ctypes, mmap
libc = ctypes.CDLL(None, use_errno=True)
libc.madvise.argtypes = [ctypes.c_void_p, ctypes.c_size_t, ctypes.c_int]
area = mmap.mmap(-1, 4 * mmap.PAGESIZE)
start = ctypes.addressof(ctypes.c_char.from_buffer(area))
print('guard', libc.madvise(start + mmap.PAGESIZE, mmap.PAGESIZE, 102), ctypes.get_errno(), flush=True)
";

/// The counter, started and listening, on a port below the kernel's ephemeral range, so no test's `bind(0)` takes it.
fn counter(fixture: &Fixture) -> (ProcessSpec, u16) {
    app(fixture, "count.py", COUNTER, "exec python3 count.py")
}

/// An app of this `source`, started by `command` and listening: what it runs as, and its port.
fn app(fixture: &Fixture, file: &str, source: &str, command: &str) -> (ProcessSpec, u16) {
    let build = build(fixture, "rev_1");
    std::fs::write(build.join(file), source).unwrap();
    let ports = std::iter::repeat_with(weft_testkit::free_port);
    let (spec, port) = start_on_one_of(ports, fixture.runtime(), |port| {
        let mut spec = spec("prj_1.rev_1.web", command, &build);
        spec.env.push(("PORT".to_owned(), port.to_string()));
        spec
    });
    eventually(|| fixture.runtime().listening(&spec.id) == Some(true));
    (spec, port)
}

/// Whether anything on the server takes connections on `port`: pasta does as soon as it has made an app's network,
/// before the app listens inside, so a test waits for that with `Runtime::listening`, as the agent does.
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
    assert!(
        (0..5).any(|_| takes_an_app_up_again_on_its_port()),
        "something answered on every port while its app was frozen, or took it before the app was back"
    );
}

/// The test above on one port. False where something listens on the port of the frozen app: another test may have taken
/// it, so all of it is done again, with another app on another port. A runtime that keeps the port does so on each.
fn takes_an_app_up_again_on_its_port() -> bool {
    let fixture = fixture();
    let runtime = fixture.runtime();
    assert_eq!(runtime.snapshots(), Ok(()), "CRIU cannot snapshot here");
    let (spec, port) = counter(&fixture);
    assert_eq!((ask(port), ask(port)), ("1".to_owned(), "2".to_owned()));

    runtime.checkpoint(&spec.id, &image(&fixture)).unwrap();
    assert!(runtime.processes().unwrap().is_empty(), "a snapshotted app is not running");
    if listening(port) {
        return false;
    }

    let started = Instant::now();
    let restored = runtime.restore(&spec, &image(&fixture));
    let took = started.elapsed();
    if let Err(error) = restored {
        assert!(error.to_string().contains("Address already in use"), "{error}");
        return false;
    }
    assert_eq!(runtime.processes().unwrap(), [(spec.id.clone(), ProcessStatus::Running)]);
    assert_eq!(ask(port), "3", "it lost what it had in memory");
    let first = crate::network::first_pid(runtime, &spec.id).unwrap();
    let network = |pid: &str| std::fs::read_link(format!("/proc/{pid}/ns/net")).unwrap();
    assert_ne!(network(&first.to_string()), network("self"), "restored into a network of its own");
    assert!(took < Duration::from_secs(2), "restored in {took:?}, past the PRD's two seconds");
    let said = runtime.read_output(&spec.id, 0).0;
    assert_eq!(said.matches("\"GET / HTTP/1.0\" 200").count(), 3, "its output goes on in one file: {said}");
    true
}

#[test]
fn takes_a_node_app_up_again_where_it_was() {
    let fixture = fixture();
    let runtime = fixture.runtime();
    let (spec, port) = app(&fixture, "count.js", NODE_COUNTER, "exec node count.js");
    assert_eq!((ask(port), ask(port)), ("1".to_owned(), "2".to_owned()));
    runtime.checkpoint(&spec.id, &image(&fixture)).unwrap();
    runtime.restore(&spec, &image(&fixture)).unwrap();
    assert_eq!(ask(port), "3", "it lost what it had in memory");
}

/// CRIU 4.2 lists an app's guard regions after its last mapping, out of address order, and its pagemap cache's walk
/// stops on an assertion (`pagemap-cache.c:143`) where that last mapping starts less than 512 KB into its 2 MB: on arm64,
/// whose stack is the last mapping, by chance, for an app with a thread on Ubuntu 26.04. Here, on x86-64,
/// `[vsyscall]` comes last and ends the walk first, so the test holds what keeps it from happening anywhere: the cache
/// is off, and an app with a guard region is saved and taken up again.
#[test]
fn saves_an_app_whose_memory_holds_guard_regions() {
    let fixture = fixture();
    let runtime = fixture.runtime();
    let (spec, port) = app(&fixture, "count.py", &format!("{GUARDED}{COUNTER}"), "exec python3 count.py");
    assert_eq!(ask(port), "1");
    let said = runtime.read_output(&spec.id, 0).0;
    assert!(said.contains("guard 0 0"), "the kernel made no guard region for it to save: {said}");
    runtime.checkpoint(&spec.id, &image(&fixture)).unwrap();
    let log = std::fs::read_to_string(image(&fixture).join("dump.log")).unwrap();
    assert!(log.contains("The pagemap cache is disabled"), "CRIU saved it with its pagemap cache on");
    runtime.restore(&spec, &image(&fixture)).unwrap();
    assert_eq!(ask(port), "2", "it lost what it had in memory");
}

#[test]
fn holds_a_restored_app_to_its_limits_as_they_are_now() {
    let fixture = fixture();
    let runtime = fixture.runtime();
    let (spec, port) = counter(&fixture);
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
    assert!(
        (0..5).any(|_| restores_nothing_on_a_taken_port()),
        "every port it was on was taken when it was needed"
    );
}

/// The test above on one port. False where another test took the port while nothing of this one listened on it, as the
/// app was frozen or before it started afresh: then all of it is done again, with another app on another port.
fn restores_nothing_on_a_taken_port() -> bool {
    let fixture = fixture();
    let runtime = fixture.runtime();
    let (spec, port) = counter(&fixture);
    runtime.checkpoint(&spec.id, &image(&fixture)).unwrap();
    let taken = match TcpListener::bind((Ipv4Addr::LOCALHOST, port)) {
        Ok(taken) => taken,
        Err(error) => {
            assert_eq!(error.kind(), std::io::ErrorKind::AddrInUse, "{error}");
            return false;
        }
    };
    let error = runtime.restore(&spec, &image(&fixture)).unwrap_err().to_string();
    assert!(error.starts_with("could not restore `prj_1.rev_1.web`"), "{error}");
    assert!(runtime.processes().unwrap().is_empty(), "something runs after a failed restore");
    drop(taken);
    // Started afresh instead, as the agent does.
    if let Err(error) = runtime.start(&spec) {
        assert!(error.to_string().contains("Address already in use"), "{error}");
        return false;
    }
    eventually(|| runtime.listening(&spec.id) == Some(true));
    assert_eq!(ask(port), "1");
    true
}

/// Set in the second run of the test below, inside the mount namespace its first run made.
const IN_SHARED_MOUNTS: &str = "WEFT_TEST_IN_SHARED_MOUNTS";

/// Whether something is mounted at `/sys/fs/cgroup` in this process's mount namespace.
fn cgroups_mounted() -> bool {
    let mounts = std::fs::read_to_string("/proc/self/mountinfo").unwrap();
    mounts.lines().any(|line| line.split(' ').nth(4) == Some("/sys/fs/cgroup"))
}

#[test]
fn restores_an_app_without_taking_away_what_the_server_has_mounted() {
    // Under systemd every mount on a server is shared, where CI's runner's and this sandbox's are not: the test runs
    // again in a mount namespace of its own, cut off from the machine's first and then shared throughout, as a
    // server's are, so that whatever a restore takes away is taken away only there.
    if std::env::var_os(IN_SHARED_MOUNTS).is_none() {
        let name = "snapshot::with_criu::restores_an_app_without_taking_away_what_the_server_has_mounted";
        let ran = Command::new("unshare")
            .args(["--mount", "--propagation", "private", "--", "sh", "-c"])
            .arg("mount --make-rshared / && exec \"$0\" \"$@\"")
            .arg(std::env::current_exe().unwrap())
            .args([name, "--exact", "--nocapture"])
            .env(IN_SHARED_MOUNTS, "1")
            .output()
            .unwrap();
        let said =
            format!("{}{}", String::from_utf8_lossy(&ran.stdout), String::from_utf8_lossy(&ran.stderr));
        assert!(ran.status.success() && said.contains(" 1 passed"), "{said}");
        return;
    }
    let fixture = fixture();
    let runtime = fixture.runtime();
    assert!(cgroups_mounted(), "nothing is mounted at /sys/fs/cgroup to begin with");
    let (spec, port) = counter(&fixture);
    assert_eq!(ask(port), "1");
    runtime.checkpoint(&spec.id, &image(&fixture)).unwrap();
    let restored = runtime.restore(&spec, &image(&fixture));
    assert!(cgroups_mounted(), "restoring the app took away the server's own /sys/fs/cgroup");
    restored.unwrap();
    assert_eq!(ask(port), "2", "it lost what it had in memory");
}
