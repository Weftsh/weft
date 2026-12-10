//! An app reaches what the router hands it and nothing else on its server (decision 0166): not another app's port,
//! not what else the server keeps on its loopback, at `127.0.0.1` or at the server's own address. These make real
//! containers, as root, as the runtime's other tests do.

use std::io::{Read, Write};
use std::net::{IpAddr, Ipv4Addr, SocketAddr, TcpListener, TcpStream, UdpSocket};
use std::time::Duration;

use weft_ports::Runtime;

use crate::runtime::tests::{Fixture, build, eventually, fixture, spec};

/// Serves its build folder on every address its network has, on `PORT`, as Node's `listen(port)` does; then tries
/// each `host:port` it is given, and says, a line each, whether it reached it; then `done`.
pub(crate) const PROBE: &str = "\
import http.server, os, socket, sys, threading
server = http.server.ThreadingHTTPServer(('0.0.0.0', int(os.environ['PORT'])), http.server.SimpleHTTPRequestHandler)
threading.Thread(target=server.serve_forever, daemon=True).start()
for target in sys.argv[1:]:
    host, _, port = target.rpartition(':')
    try:
        socket.create_connection((host, int(port)), timeout=3).close()
        print(target, 'reached', flush=True)
    except OSError:
        print(target, 'refused', flush=True)
print('done', flush=True)
threading.Event().wait()
";

/// A port of Weft's range that nothing here listens on, on any address.
pub(crate) fn free_app_port() -> u16 {
    use std::hash::BuildHasher;
    let random = std::collections::hash_map::RandomState::new();
    let (low, high) = weft_domain::APP_PORTS;
    (0..1000)
        .map(|n| low + u16::try_from(random.hash_one(n) % u64::from(high - low)).unwrap())
        .find(|port| TcpListener::bind((Ipv4Addr::UNSPECIFIED, *port)).is_ok())
        .unwrap()
}

/// The address a visitor reaches this server at: the kernel's choice of source for a route out.
fn own_address() -> IpAddr {
    let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).unwrap();
    socket.connect((Ipv4Addr::new(192, 0, 2, 1), 9)).unwrap();
    socket.local_addr().unwrap().ip()
}

/// Whether what listens at `address` answers an HTTP request with a build's page.
pub(crate) fn answers(address: SocketAddr) -> bool {
    let Ok(mut stream) = TcpStream::connect_timeout(&address, Duration::from_secs(2)) else { return false };
    stream.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
    let mut answer = String::new();
    stream.write_all(b"GET / HTTP/1.0\r\n\r\n").is_ok()
        && stream.read_to_string(&mut answer).is_ok()
        && answer.contains("<h1>")
}

/// What became of `target`, as a probe said it.
pub(crate) fn came_to(output: &str, target: &str) -> Option<String> {
    output.lines().find_map(|line| line.strip_prefix(&format!("{target} ")).map(str::to_owned))
}

#[test]
fn an_app_reaches_neither_another_app_nor_anything_else_on_the_servers_loopback() {
    reaches_only_its_own_port(&fixture());
}

/// Two apps under `fixture`'s runtime: the second reaches neither the first's port, at the loopback or the server's own
/// address, nor what else the server keeps on its loopback; it reaches its own port, and the router reaches it there.
pub(crate) fn reaches_only_its_own_port(fixture: &Fixture) {
    let runtime = fixture.runtime();
    let other = build(fixture, "rev_1");
    std::fs::write(other.join("probe.py"), PROBE).unwrap();
    let other_port = free_app_port();
    let mut first = spec("prj_1.rev_1.web", "exec python3 probe.py", &other);
    first.env.push(("PORT".to_owned(), other_port.to_string()));
    runtime.start(&first).unwrap();
    eventually(|| answers(SocketAddr::from((Ipv4Addr::LOCALHOST, other_port))));
    // Something else the server keeps on its loopback: a self-hosted control plane's Postgres, say.
    let private = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let private = private.local_addr().unwrap().port();

    let app = build(fixture, "rev_2");
    std::fs::write(app.join("probe.py"), PROBE).unwrap();
    let port = free_app_port();
    let targets = [
        format!("127.0.0.1:{other_port}"),
        format!("{}:{other_port}", own_address()),
        format!("127.0.0.1:{private}"),
        format!("127.0.0.1:{port}"),
    ];
    let command = format!("exec python3 probe.py {}", targets.join(" "));
    let mut second = spec("prj_1.rev_2.web", &command, &app);
    second.env.push(("PORT".to_owned(), port.to_string()));
    runtime.start(&second).unwrap();
    eventually(|| runtime.read_output("prj_1.rev_2.web", 0).0.contains("done"));
    let output = runtime.read_output("prj_1.rev_2.web", 0).0;
    for target in &targets[..3] {
        assert_eq!(came_to(&output, target).as_deref(), Some("refused"), "{target}:\n{output}");
    }
    assert_eq!(came_to(&output, &targets[3]).as_deref(), Some("reached"), "its own port:\n{output}");
    assert!(answers(SocketAddr::from((Ipv4Addr::LOCALHOST, port))), "the router reaches it on the loopback");
    assert_eq!(runtime.listening("prj_1.rev_2.web"), Some(true), "the runtime sees it listen, inside");
}

/// An app that listens only on its own loopback, as one may (`127.0.0.1`, or `localhost`), is reached through its port
/// on the server's loopback, the router's connection coming from its own loopback, as on the server's network. Ubuntu
/// 26.04's pasta hands such a connection to the network's own address unless asked not to, and the router's
/// connection was reset (CI's run of `e70e1ab`).
#[test]
fn reaches_an_app_that_listens_only_on_its_own_loopback() {
    let fixture = fixture();
    let runtime = fixture.runtime();
    let port = free_app_port();
    let mut app = spec(
        "prj_1.rev_1.web",
        "exec python3 -m http.server --bind 127.0.0.1 \"$PORT\"",
        &build(&fixture, "rev_1"),
    );
    app.env.push(("PORT".to_owned(), port.to_string()));
    runtime.start(&app).unwrap();
    eventually(|| runtime.listening(&app.id) == Some(true));
    assert!(answers(SocketAddr::from((Ipv4Addr::LOCALHOST, port))), "the router reaches it on its loopback");
    eventually(|| runtime.read_output(&app.id, 0).0.contains("\"GET / HTTP/1.0\" 200"));
    let said = runtime.read_output(&app.id, 0).0;
    let asked = said.lines().find(|line| line.contains("\"GET / HTTP/1.0\"")).unwrap_or_default();
    assert!(asked.starts_with("127.0.0.1 "), "the router's connection comes from its own loopback: {said}");
}

/// An app's container gone without its network (deleted from under the runtime, say, by hand) is started again under
/// its id: the network the last one kept goes with its bundle, and pasta is never left running for no container.
#[test]
fn never_leaves_a_network_behind_when_an_app_starts_again_under_its_id() {
    let fixture = fixture();
    let runtime = fixture.runtime();
    let id = "prj_1.rev_1.worker";
    let worker = spec(id, "exec sleep 600", &build(&fixture, "rev_1"));
    runtime.start(&worker).unwrap();
    let kept = |file: &str| std::fs::read_to_string(runtime.bundle(id).join(file)).ok();
    let first = crate::procs::Proc::read(&kept("pasta.pid").unwrap()).unwrap();
    runtime.call(["delete", "--force", id]).unwrap();
    assert!(first.runs_as(&crate::network::PASTAS), "its network outlives the container");
    runtime.start(&worker).unwrap();
    assert!(!first.runs_as(&crate::network::PASTAS), "the last network goes as the bundle is made again");
    let second = crate::procs::Proc::read(&kept("pasta.pid").unwrap()).unwrap();
    assert!(second.runs_as(&crate::network::PASTAS), "and the new container has one of its own");
    runtime.stop(id).unwrap();
    assert!(!second.runs_as(&crate::network::PASTAS));
}

/// An app whose pasta ended while it ran (a crash, a kill by hand) reads as exited, so the agent leaves it out of the
/// router and starts it again: the holder pasta started keeps pasta's sockets, so the app's port on the server still
/// took connections that nothing answered, and the app read as running (#257's hand run). Started again under its id,
/// it is reached on its port.
#[test]
fn reads_an_app_whose_network_ended_as_exited_and_starts_it_again() {
    let fixture = fixture();
    let runtime = fixture.runtime();
    let port = free_app_port();
    let mut app = spec("prj_1.rev_1.web", "exec python3 -m http.server \"$PORT\"", &build(&fixture, "rev_1"));
    app.env.push(("PORT".to_owned(), port.to_string()));
    runtime.start(&app).unwrap();
    eventually(|| runtime.listening(&app.id) == Some(true));
    let kept = |file: &str| std::fs::read_to_string(runtime.bundle(&app.id).join(file)).ok();
    let pasta = crate::procs::Proc::read(&kept("pasta.pid").unwrap()).unwrap();
    pasta.kill_as(&crate::network::PASTAS);
    eventually(|| !pasta.runs_as(&crate::network::PASTAS));
    let status = runtime.processes();
    let Some((_, weft_ports::ProcessStatus::Exited { output_tail, .. })) = status.first() else {
        panic!("an app no one can reach reads as running: {status:?}")
    };
    assert!(output_tail.contains("network"), "it says why: {output_tail}");
    runtime.start(&app).unwrap();
    eventually(|| runtime.listening(&app.id) == Some(true));
    assert!(answers(SocketAddr::from((Ipv4Addr::LOCALHOST, port))), "reached on its port once started again");
    runtime.stop(&app.id).unwrap();
}
