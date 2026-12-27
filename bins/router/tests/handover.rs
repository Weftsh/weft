//! The router moves to the next release with nobody refused (decision 0115): the real binary, started from a
//! releases folder as systemd starts it, under steady requests while `current` changes.
#![cfg(test)]

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::os::unix::fs::{PermissionsExt, symlink};
use std::os::unix::net::{UnixDatagram, UnixListener};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};

use weft_testkit::TempDir;

/// An agent that answers every hello, and everything else as done.
fn agent(data: &Path) {
    let listener = UnixListener::bind(data.join(weft_contracts::AGENT_SOCKET)).unwrap();
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            std::thread::spawn(move || {
                let mut answers = stream.try_clone().unwrap();
                for line in BufReader::new(stream).lines().map_while(Result::ok) {
                    let answer = if line.contains("\"hello\"") {
                        r#"{"answer":"hello","frozen":[]}"#
                    } else {
                        r#"{"answer":"done"}"#
                    };
                    if writeln!(answers, "{answer}").is_err() {
                        return;
                    }
                }
            });
        }
    });
}

/// The lines of its own that each router hands to the agent whose data is in `data`.
fn own_lines(data: &Path) -> mpsc::Receiver<String> {
    let socket = UnixDatagram::bind(data.join(weft_contracts::LINES_SOCKET)).unwrap();
    let (send, receive) = mpsc::channel();
    std::thread::spawn(move || {
        let mut datagram = vec![0; weft_contracts::LARGEST_LINE];
        while let Ok(length) = socket.recv(&mut datagram) {
            let line = weft_contracts::RouterLine::read(&datagram[..length]).expect("a line of the router's");
            if send.send(line.message).is_err() {
                return;
            }
        }
    });
    receive
}

/// `current` made to lead to `version`, in one step, as the agent switches it.
fn switch(releases: &Path, version: &str) {
    let next = releases.join("current.next");
    let _stale = std::fs::remove_file(&next);
    symlink(version, &next).unwrap();
    std::fs::rename(&next, releases.join("current")).unwrap();
}

/// The router's lines on standard error, its own and every router it starts.
fn lines(child: &mut Child) -> mpsc::Receiver<String> {
    let (send, receive) = mpsc::channel();
    let stderr = child.stderr.take().unwrap();
    std::thread::spawn(move || {
        for line in BufReader::new(stderr).lines().map_while(Result::ok) {
            eprintln!("router: {line}");
            if send.send(line).is_err() {
                return;
            }
        }
    });
    receive
}

fn wait_for(lines: &mpsc::Receiver<String>, words: &str) -> String {
    let deadline = Instant::now() + Duration::from_secs(60);
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        match lines.recv_timeout(left) {
            Ok(line) if line.contains(words) => return line,
            Ok(_) => {}
            Err(error) => panic!("the router never said {words:?}: {error}"),
        }
    }
}

/// One whole request: true when an answer came back.
fn ask(address: SocketAddr) -> bool {
    let Ok(mut stream) = TcpStream::connect(address) else { return false };
    let _limit = stream.set_read_timeout(Some(Duration::from_secs(10)));
    let sent = stream.write_all(b"GET / HTTP/1.1\r\nHost: shop.weft.test\r\nConnection: close\r\n\r\n");
    let mut answer = String::new();
    sent.is_ok() && stream.read_to_string(&mut answer).is_ok() && answer.starts_with("HTTP/1.1 ")
}

/// Requests from four visitors at once until stopped: how many were answered, and how many were not.
struct Load {
    stop: Arc<AtomicBool>,
    answered: Arc<AtomicUsize>,
    failed: Arc<Mutex<Vec<Duration>>>,
    visitors: Vec<std::thread::JoinHandle<()>>,
}

impl Load {
    fn on(address: SocketAddr) -> Self {
        let (stop, answered, failed) = (Arc::new(AtomicBool::new(false)), Arc::default(), Arc::default());
        let started = Instant::now();
        let visitors = (0..4)
            .map(|_| {
                let (stop, answered, failed): (Arc<AtomicBool>, Arc<AtomicUsize>, Arc<Mutex<Vec<Duration>>>) =
                    (Arc::clone(&stop), Arc::clone(&answered), Arc::clone(&failed));
                std::thread::spawn(move || {
                    while !stop.load(Ordering::Relaxed) {
                        if ask(address) {
                            answered.fetch_add(1, Ordering::Relaxed);
                        } else {
                            failed.lock().unwrap().push(started.elapsed());
                        }
                    }
                })
            })
            .collect();
        Self { stop, answered, failed, visitors }
    }

    fn answered(&self) -> usize {
        self.answered.load(Ordering::Relaxed)
    }

    fn end(self) -> (usize, Vec<Duration>) {
        self.stop.store(true, Ordering::Relaxed);
        for visitor in self.visitors {
            visitor.join().unwrap();
        }
        (self.answered.load(Ordering::Relaxed), self.failed.lock().unwrap().clone())
    }
}

/// A router left running by a failed test is stopped all the same.
struct Stops(Vec<u32>);

impl Drop for Stops {
    fn drop(&mut self) {
        for pid in &self.0 {
            let _stopped = Command::new("kill").args(["-KILL", &pid.to_string()]).status();
        }
    }
}

fn exe(pid: u32) -> PathBuf {
    std::fs::read_link(format!("/proc/{pid}/exe")).unwrap()
}

/// A data folder and a releases folder in `dir`: this router as 1.4.0, which `current` leads to, and as 1.5.0, and
/// 1.6.0, a release whose router cannot serve.
fn folders(dir: &TempDir) -> (PathBuf, PathBuf) {
    let (data, releases) = (dir.path().join("data"), dir.path().join("releases"));
    std::fs::create_dir_all(&data).unwrap();
    for version in ["1.4.0", "1.5.0", "1.6.0"] {
        std::fs::create_dir_all(releases.join(version)).unwrap();
    }
    for version in ["1.4.0", "1.5.0"] {
        std::fs::copy(env!("CARGO_BIN_EXE_weft-router"), releases.join(version).join("weft-router")).unwrap();
    }
    let broken = releases.join("1.6.0").join("weft-router");
    std::fs::write(&broken, "#!/bin/sh\necho 'this release is broken' >&2\nexit 1\n").unwrap();
    std::fs::set_permissions(&broken, std::fs::Permissions::from_mode(0o755)).unwrap();
    switch(&releases, "1.4.0");
    (data, releases)
}

/// The router `current` leads to, started as systemd would start it: the process, its lines and where it serves.
fn start(data: &Path, releases: &Path) -> (Child, mpsc::Receiver<String>, SocketAddr) {
    let mut router = Command::new(releases.join("current").join("weft-router"))
        .env("WEFT_DATA_DIR", data)
        .env("WEFT_ROUTER_LISTEN", "127.0.0.1:0")
        .env_remove("INVOCATION_ID")
        .env_remove("NOTIFY_SOCKET")
        .env_remove("WEFT_ROUTER_TLS_LISTEN")
        .stdin(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let said = lines(&mut router);
    let on = wait_for(&said, "INFO weft router serves over HTTP ");
    let address: SocketAddr =
        on.split("address=").nth(1).and_then(|s| s.split_whitespace().next()).unwrap().parse().unwrap();
    assert!(ask(address), "the first router answers");
    (router, said, address)
}

/// The process a router's "handed over" names, in `pid`.
fn handed_to(line: &str) -> u32 {
    line.split("pid=").nth(1).and_then(|s| s.split_whitespace().next()).unwrap().parse().unwrap()
}

#[test]
fn moves_to_the_next_release_with_nobody_refused_and_stays_on_one_that_cannot_serve() {
    let dir = TempDir::new("router-handover");
    let (data, releases) = folders(&dir);
    agent(&data);
    let sent = own_lines(&data);
    let (mut first, said, address) = start(&data, &releases);
    let mut stops = Stops(vec![first.id()]);

    let load = Load::on(address);
    while load.answered() < 50 {
        std::thread::sleep(Duration::from_millis(10));
    }
    switch(&releases, "1.5.0");
    // The router taking over shares this one's output, and its first line has a level too.
    wait_for(&said, "INFO weft router serves over HTTP ");
    let pid = handed_to(&wait_for(&said, "INFO weft router handed over"));
    stops.0.push(pid);
    let deadline = Instant::now() + Duration::from_secs(30);
    let status = loop {
        if let Some(status) = first.try_wait().unwrap() {
            break status;
        }
        assert!(Instant::now() < deadline, "the old router did not go once it had handed over");
        std::thread::sleep(Duration::from_millis(50));
    };
    assert!(status.success(), "the old router went with {status}");
    let before = load.answered();
    while load.answered() < before + 50 {
        std::thread::sleep(Duration::from_millis(10));
    }
    let (answered, failed) = load.end();
    assert!(
        failed.is_empty(),
        "{} of {} requests were not answered, at {failed:?}",
        failed.len(),
        answered + failed.len()
    );
    assert_eq!(exe(pid), releases.join("1.5.0").join("weft-router").canonicalize().unwrap());
    // Each of the two hands the agent its own lines as they change places, in whichever order.
    let mut said_by =
        ["weft router serving in place of the router before it", "weft router handed over"].to_vec();
    while !said_by.is_empty() {
        let line = wait_for(&sent, "weft router");
        said_by.retain(|said| !line.contains(said));
    }

    // A release that cannot serve changes nothing: the router serves on from the release it runs.
    switch(&releases, "1.6.0");
    wait_for(&said, "did not take over");
    assert!(ask(address), "the router serves on");
    assert_eq!(exe(pid), releases.join("1.5.0").join("weft-router").canonicalize().unwrap());
}

#[test]
fn moves_as_soon_as_an_agent_restarting_beside_it_answers_again() {
    // An install moves `current` and restarts the agent together (decision 0175), as an agent taking a release does:
    // the new router hears no hello until the next agent listens, which can take longer than a first try lasts (an
    // agent finishing its job, then starting up; on GitHub's arm64 runner, longer than the 20 s a new router once
    // waited, so the old one tried again a minute later, after the install had restarted it).
    let dir = TempDir::new("router-handover-agent-restart");
    let (data, releases) = folders(&dir);
    agent(&data);
    let (first, said, address) = start(&data, &releases);
    let mut stops = Stops(vec![first.id()]);
    let load = Load::on(address);
    while load.answered() < 50 {
        std::thread::sleep(Duration::from_millis(10));
    }
    std::fs::remove_file(data.join(weft_contracts::AGENT_SOCKET)).unwrap();
    switch(&releases, "1.5.0");
    std::thread::sleep(Duration::from_secs(25));
    agent(&data);
    let back = Instant::now();
    let pid = handed_to(&wait_for(&said, "INFO weft router handed over"));
    stops.0.push(pid);
    let waited = back.elapsed();
    assert!(
        waited < Duration::from_secs(10),
        "the router handed over {waited:?} after the agent answered again"
    );
    let (answered, failed) = load.end();
    assert!(failed.is_empty(), "{} of {} requests were not answered", failed.len(), answered + failed.len());
    assert_eq!(exe(pid), releases.join("1.5.0").join("weft-router").canonicalize().unwrap());
}
