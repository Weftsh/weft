//! An app's port is closed to everyone but the server itself (decisions 0076 and 0166). An app listens on every
//! address it has, as Node's `listen(port)` and `next start` do; then it is asked from this machine at the server's
//! own address, the way a visitor's packets arrive, and at `127.0.0.1`, the way the router asks. In a container, its
//! network is its own, and the server's loopback alone is joined to it; a program in Weft's range of ports on the
//! server's own network (one an agent before decision 0166 started, say) is closed by the rules every install loads,
//! put into a table of the test's own.

use std::io::{Read, Write};
use std::net::{IpAddr, Ipv4Addr, SocketAddr, TcpListener, TcpStream, UdpSocket};
use std::process::{Child, Command, Stdio};
use std::time::Duration;

use weft_domain::{APP_PORTS, firewall_rules};
use weft_ports::Runtime;

use crate::runtime::tests::{build, eventually, fixture, spec};

/// Serves its build folder on every address the server has.
const EVERY_ADDRESS: &str = "\
import http.server, os
http.server.ThreadingHTTPServer(('0.0.0.0', int(os.environ['PORT'])), http.server.SimpleHTTPRequestHandler).serve_forever()
";

/// The test's own copy of the rules, taken out again however the test ends.
struct Rules(String);

impl Rules {
    fn load() -> Rules {
        let table = format!("weft_test_{}", std::process::id());
        let mut nft = Command::new("nft").args(["-f", "-"]).stdin(Stdio::piped()).spawn().expect(
            "nftables is on every Weft server (decision 0076), and these tests need it: install nftables",
        );
        nft.stdin.take().unwrap().write_all(firewall_rules(&table).as_bytes()).unwrap();
        assert!(nft.wait().unwrap().success(), "the rules load");
        Rules(table)
    }
}

impl Drop for Rules {
    fn drop(&mut self) {
        drop(Command::new("nft").args(["delete", "table", "inet", &self.0]).status());
    }
}

/// The address this server's packets leave from, which is the one a visitor reaches it at: the kernel's choice
/// of source for a route out (a UDP socket's connect sends nothing).
fn own_address() -> IpAddr {
    let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).unwrap();
    socket.connect((Ipv4Addr::new(192, 0, 2, 1), 9)).expect("a route out of this machine");
    let address = socket.local_addr().unwrap().ip();
    assert!(!address.is_loopback() && !address.is_unspecified(), "{address}");
    address
}

/// A port in Weft's range that nothing here listens on, on any address.
fn free_app_port() -> u16 {
    let (low, high) = APP_PORTS;
    let start = low + u16::try_from(std::process::id() % u32::from(high - low)).unwrap();
    (start..=high)
        .chain(low..start)
        .find(|port| TcpListener::bind((Ipv4Addr::UNSPECIFIED, *port)).is_ok())
        .expect("a free port in Weft's range")
}

/// Serves `build` on the server's own network, on every address, as an app no container holds.
struct Uncontained(Child);

impl Uncontained {
    fn serve(build: &std::path::Path, port: u16) -> Uncontained {
        let child = Command::new("python3")
            .arg("serve.py")
            .current_dir(build)
            .env("PORT", port.to_string())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        Uncontained(child)
    }
}

impl Drop for Uncontained {
    fn drop(&mut self) {
        drop(self.0.kill());
        drop(self.0.wait());
    }
}

/// Whether the app answers a request sent to `address`.
fn answers(address: SocketAddr) -> bool {
    let Ok(mut stream) = TcpStream::connect_timeout(&address, Duration::from_secs(2)) else { return false };
    stream.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
    let mut answer = String::new();
    stream.write_all(b"GET / HTTP/1.0\r\n\r\n").is_ok()
        && stream.read_to_string(&mut answer).is_ok()
        && answer.contains("<h1>rev_1</h1>")
}

#[test]
fn an_app_in_a_container_is_reached_on_the_servers_loopback_alone() {
    let fixture = fixture();
    let runtime = fixture.runtime();
    let build = build(&fixture, "rev_1");
    std::fs::write(build.join("serve.py"), EVERY_ADDRESS).unwrap();
    let port = free_app_port();
    let mut spec = spec("prj_1.rev_1.web", "exec python3 serve.py", &build);
    spec.env.push(("PORT".to_owned(), port.to_string()));
    runtime.start(&spec).unwrap();
    let loopback = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
    let outside = SocketAddr::new(own_address(), port);
    eventually(|| answers(loopback));
    assert!(!answers(outside), "no rules, and still no visitor reaches it at {outside}, around the router");
}

#[test]
fn an_app_on_the_servers_own_network_is_closed_by_the_rules() {
    let fixture = fixture();
    let build = build(&fixture, "rev_1");
    std::fs::write(build.join("serve.py"), EVERY_ADDRESS).unwrap();
    let port = free_app_port();
    let _app = Uncontained::serve(&build, port);
    let loopback = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
    let outside = SocketAddr::new(own_address(), port);
    eventually(|| answers(loopback));
    assert!(answers(outside), "without the rules, anyone reaches the app at {outside}, around the router");

    let rules = Rules::load();
    assert!(!answers(outside), "the rules keep a visitor from the app at {outside}");
    assert!(answers(loopback), "the router, on 127.0.0.1, still reaches it");
    drop(rules);
    assert!(answers(outside), "the test's rules are gone with it");
}
