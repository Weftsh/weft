//! An app reaches what the router hands it and nothing else on its server (decision 0166): not another app's port,
//! not what else the server keeps on its loopback, at `127.0.0.1` or at the server's own address. These make real
//! containers, as root, as the runtime's other tests do.

use std::io::{Read, Write};
use std::net::{IpAddr, Ipv4Addr, SocketAddr, TcpListener, TcpStream, UdpSocket};
use std::path::Path;
use std::time::Duration;

use weft_ports::Runtime;

use crate::runtime::RuncRuntime;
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

/// Tries each `host:port` it is given (an IPv6 host in brackets) and says, a line each, `reached` or the error the
/// connection ended with; then, as `bound` and the target, what became of a datagram from a socket bound to the
/// network's interface, for which routes that refuse an address count for nothing; then `done`.
pub(crate) const ASK: &str = "\
import errno, socket, sys
targets = [(t, t.rpartition(':')[0].strip('[]'), int(t.rpartition(':')[2])) for t in sys.argv[1:]]
for target, host, port in targets:
    try:
        socket.create_connection((host, port), timeout=3).close()
        print(target, 'reached', flush=True)
    except OSError as error:
        print(target, errno.errorcode.get(error.errno, 'timeout'), flush=True)
interface = next(name for _, name in socket.if_nameindex() if name != 'lo')
for target, host, port in targets:
    try:
        family = socket.AF_INET6 if ':' in host else socket.AF_INET
        with socket.socket(family, socket.SOCK_DGRAM) as bound:
            bound.setsockopt(socket.SOL_SOCKET, socket.SO_BINDTODEVICE, interface.encode())
            bound.sendto(b'', (host, port))
        print('bound', target, 'sent', flush=True)
    except OSError as error:
        print('bound', target, errno.errorcode.get(error.errno, 'timeout'), flush=True)
print('done', flush=True)
";

/// Where a cloud's metadata service answers (`169.254.169.254`, in most) and the first address of every range a
/// container's network is to refuse (`container_network::REFUSED`), so an address in the table that nothing refuses
/// fails here.
pub(crate) fn metadata() -> Vec<String> {
    let (four, six) = weft_domain::container_network::refused_routes();
    let first = |range: &String| range.split('/').next().unwrap().to_owned();
    let four = four.iter().map(|range| format!("{}:80", first(range)));
    let six = six.iter().map(|range| format!("[{}]:80", first(range)));
    ["169.254.169.254:80".to_owned(), "169.254.169.253:53".to_owned()]
        .into_iter()
        .chain(four)
        .chain(six)
        .collect()
}

/// Each of `metadata`, as a probe said it: refused by the container's own network, so nothing leaves for it, whatever
/// answers there on the server's side. By its routes (`EACCES`; an IPv6 link-local address is no address without its
/// interface, `EINVAL`), and by its firewall where a socket is bound to the interface (`EPERM`). On a kernel with no
/// IPv6 (this cloud sandbox's) no IPv6 socket can be made.
pub(crate) fn refused_every_metadata_address(output: &str) {
    let six = Path::new("/proc/net/if_inet6").exists();
    for target in &metadata() {
        let (asked, bound) = match target {
            target if target.starts_with('[') && !six => ("EAFNOSUPPORT", "EAFNOSUPPORT"),
            target if target.starts_with("[fe80:") => ("EINVAL", "EPERM"),
            _ => ("EACCES", "EPERM"),
        };
        assert_eq!(came_to(output, target).as_deref(), Some(asked), "{target}:\n{output}");
        let target = format!("bound {target}");
        assert_eq!(came_to(output, &target).as_deref(), Some(bound), "{target}:\n{output}");
    }
}

#[test]
fn an_app_never_reaches_a_clouds_metadata_service() {
    reaches_no_metadata_service(&fixture());
}

/// An app under `fixture`'s runtime asks every address a cloud's metadata service answers at, and its own network
/// refuses each.
pub(crate) fn reaches_no_metadata_service(fixture: &Fixture) {
    let runtime = fixture.runtime();
    let app = build(fixture, "rev_1");
    std::fs::write(app.join("ask.py"), ASK).unwrap();
    let id = "prj_1.rev_1.worker";
    runtime.start(&spec(id, &format!("exec python3 ask.py {}", metadata().join(" ")), &app)).unwrap();
    eventually(|| runtime.read_output(id, 0).0.contains("done"));
    refused_every_metadata_address(&runtime.read_output(id, 0).0);
    runtime.stop(id).unwrap();
}

/// Asks the metadata service again and again, and says each time what became of it, as `ASK` says it.
pub(crate) const ASK_AGAIN: &str = "\
import errno, socket, time
while True:
    try:
        socket.create_connection(('169.254.169.254', 80), timeout=1).close()
        print('reached', flush=True)
    except OSError as error:
        print(errno.errorcode.get(error.errno, 'timeout'), flush=True)
    time.sleep(0.2)
";

/// An app an earlier agent started, before networks refused a cloud's metadata service (decision 0179), is refused it
/// as soon as the next runtime takes it over (an agent upgraded with its apps running), not only once it next starts.
#[test]
fn refuses_a_clouds_metadata_service_to_an_app_it_takes_over() {
    refuses_metadata_to_what_it_takes_over(&mut fixture(), |dir, cgroups| RuncRuntime::new(dir, cgroups));
}

/// Makes the network `holder` holds what an earlier agent's was: nothing refused in it.
pub(crate) fn refuses_nothing_as_before(holder: u32) {
    let table = weft_domain::container_network::REFUSED_TABLE;
    let undone = format!("nft delete table inet {table} && ip route flush type prohibit");
    let done = std::process::Command::new("nsenter")
        .args(["--target", &holder.to_string(), "--net", "sh", "-c", &undone])
        .output()
        .unwrap();
    assert!(done.status.success(), "{}", String::from_utf8_lossy(&done.stderr));
}

/// The app in `fixture` asks the metadata service again and again while its network refuses nothing, as an earlier
/// agent's did; then the runtime `next` makes takes it over, and it is refused.
pub(crate) fn refuses_metadata_to_what_it_takes_over(
    fixture: &mut Fixture,
    next: impl FnOnce(&Path, &str) -> std::io::Result<RuncRuntime>,
) {
    let app = build(fixture, "rev_1");
    std::fs::write(app.join("ask.py"), ASK_AGAIN).unwrap();
    let id = "prj_1.rev_1.worker";
    fixture.runtime().start(&spec(id, "exec python3 ask.py", &app)).unwrap();
    let kept = std::fs::read_to_string(fixture.runtime().bundle(id).join("holder.pid")).unwrap();
    let holder = crate::procs::Proc::read(&kept).unwrap().pid;
    refuses_nothing_as_before(holder);
    let last_said = |runtime: &RuncRuntime, since: u64| {
        runtime.read_output(id, since).0.lines().last().map(str::to_owned)
    };
    let since = fixture.runtime().read_output(id, 0).1;
    eventually(|| last_said(fixture.runtime(), since).is_some_and(|said| said != "EACCES"));
    fixture.runtime().hand_over();
    drop(fixture.runtime.take());
    let next = next(&fixture.dir.path().join("run"), &fixture.cgroups).unwrap();
    let since = next.read_output(id, 0).1;
    eventually(|| last_said(&next, since).as_deref() == Some("EACCES"));
    fixture.runtime = Some(next);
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

/// An idle TCP socket with `SO_KEEPALIVE` (1 s delay) stays open well past `delay + 15 s` through pasta (decision
/// 0202). Ubuntu 24.04's pasta treated keep-alive probes as duplicate ACKs and dropped the connection with
/// `ETIMEDOUT` at that mark; a fixed pasta acknowledges them.
#[test]
fn keeps_an_idle_tcp_socket_alive_past_its_first_keepalive_probe() {
    let fixture = fixture();
    let runtime = fixture.runtime();
    let host = own_address();
    let listener = TcpListener::bind(SocketAddr::from((host, 0))).unwrap();
    let port = listener.local_addr().unwrap().port();
    let echo = std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        stream.set_read_timeout(Some(Duration::from_secs(60))).unwrap();
        let mut buf = [0u8; 64];
        loop {
            match stream.read(&mut buf) {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    if stream.write_all(&buf[..n]).is_err() {
                        break;
                    }
                }
            }
        }
    });
    // TCP_KEEPIDLE / KEEPINTVL / KEEPCNT: one-second probes, as Node's setKeepAlive(true, 1000) starts, so a buggy
    // pasta fails inside ~16 s and a fixed one is still usable after 20 s.
    const PROBE: &str = "\
import socket, sys, time
host, port = sys.argv[1], int(sys.argv[2])
s = socket.create_connection((host, port), timeout=5)
s.setsockopt(socket.SOL_SOCKET, socket.SO_KEEPALIVE, 1)
s.setsockopt(socket.IPPROTO_TCP, socket.TCP_KEEPIDLE, 1)
s.setsockopt(socket.IPPROTO_TCP, socket.TCP_KEEPINTVL, 1)
s.setsockopt(socket.IPPROTO_TCP, socket.TCP_KEEPCNT, 9)
s.sendall(b'hi\\n')
assert s.recv(16) == b'hi\\n', 'first write'
time.sleep(20)
s.sendall(b'still\\n')
assert s.recv(16) == b'still\\n', 'after keepalive idle'
print('ok', flush=True)
";
    let app = build(&fixture, "rev_keepalive");
    std::fs::write(app.join("keepalive.py"), PROBE).unwrap();
    let id = "prj_1.rev_keepalive.worker";
    let command = format!("exec python3 keepalive.py {host} {port}");
    runtime.start(&spec(id, &command, &app)).unwrap();
    // 20 s idle inside the container, plus start-up: longer than `eventually`'s 10 s.
    let started = std::time::Instant::now();
    while !runtime.read_output(id, 0).0.contains("ok") && runtime.status(id).is_some() {
        assert!(
            started.elapsed() < Duration::from_secs(35),
            "keepalive probe never finished:\n{}",
            runtime.read_output(id, 0).0
        );
        std::thread::sleep(Duration::from_millis(100));
    }
    let output = runtime.read_output(id, 0).0;
    assert!(
        output.contains("ok"),
        "keepalive TCP through pasta must stay up past delay+15s (decision 0202):\n{output}"
    );
    runtime.stop(id).unwrap();
    drop(echo.join());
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
    let status = runtime.processes().unwrap();
    let Some((_, weft_ports::ProcessStatus::Exited { output_tail, .. })) = status.first() else {
        panic!("an app no one can reach reads as running: {status:?}")
    };
    assert!(output_tail.contains("network"), "it says why: {output_tail}");
    runtime.start(&app).unwrap();
    eventually(|| runtime.listening(&app.id) == Some(true));
    assert!(answers(SocketAddr::from((Ipv4Addr::LOCALHOST, port))), "reached on its port once started again");
    runtime.stop(&app.id).unwrap();
}
