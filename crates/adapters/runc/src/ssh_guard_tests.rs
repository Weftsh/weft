//! The table the runtime service keeps to shut an address out of SSH, loaded as it loads it (nft is given the text as
//! its argument), in a network namespace of the test's own and never on this machine's network. Then SSH and the
//! router's ports are called from outside, by an address that is blocked and by one that is not. Whom the service blocks
//! is tried in `bins/agent/src/ssh_guard_blocking_tests.rs`.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, TcpStream};
use std::process::{Child, Command};
use std::time::Duration;

use weft_domain::ssh::guard_rules::{
    SSH_GUARD_TABLE, guard_block, guard_removal, guard_rules, guard_unblock, guard_unblock_all,
};
use weft_domain::{LOCKDOWN_TABLE, lockdown_rules};
use weft_testkit::time_that_ran::Limit;

use crate::lockdown_tests::{Namespace, run};

/// Listens on each port it is given, at the address before them, and sends back what it is sent.
const ECHO: &str = "\
import socket, sys, threading
def echo(c):
    while (said := c.recv(16)): c.sendall(said)
def serve(s):
    while True:
        threading.Thread(target=echo, args=(s.accept()[0],), daemon=True).start()
at = sys.argv[1]
for port in sys.argv[2:]:
    s = socket.create_server((at, int(port)), family=socket.AF_INET6 if ':' in at else socket.AF_INET)
    threading.Thread(target=serve, args=(s,), daemon=True).start()
print('ready', flush=True)
sys.stdin.read()
";

/// Connects from an address to one, at each port, all at once: says of each whether it answered, refused or was silent.
const VISITOR: &str = "\
import socket, sys
from concurrent.futures import ThreadPoolExecutor
source, host, *ports = sys.argv[1:]
def visit(port):
    try:
        c = socket.create_connection((host, int(port)), timeout=0.9, source_address=(source, 0))
        c.settimeout(5); c.sendall(b'hi'); return 'answered' if c.recv(2) == b'hi' else 'closed'
    except ConnectionRefusedError: return 'refused'
    except TimeoutError: return 'silent'
print(*ThreadPoolExecutor(8).map(visit, ports))
";

const SSH: [u16; 2] = [22, 2222];
const LONG: Duration = Duration::from_secs(600);

/// A server with SSH on two ports and the router on 80 and 443. Ports 80 and 5432 stand for what is not SSH.
struct Server {
    ns: Namespace,
    echo: Child,
    /// Another IPv4 address of whoever calls.
    other: Ipv4Addr,
    /// Where calls come from, when not from this machine itself.
    callers: Option<Callers>,
}

/// The callers' own namespace, by its name; it goes however the test ends, and the cable with it.
struct Callers(String);

impl Drop for Callers {
    fn drop(&mut self) {
        drop(Command::new("ip").args(["netns", "del", &self.0]).status());
    }
}

impl Server {
    fn new() -> Server {
        let ns = Namespace::new();
        let (here, there) = Namespace::cable();
        let [_, _, third, fourth] = ns.outside.octets();
        let other = Ipv4Addr::new(10, 232, third, fourth);
        let route = format!("{other}/32");
        run(&["ip", "addr", "add", &route, "dev", &here]);
        run(&ns.exec(&["ip", "route", "add", &route, "dev", &there]));
        Server::listening(ns, "0.0.0.0", other, None)
    }

    /// The same over IPv6, called from two addresses of each of two /64s ([`outside6`]) in a namespace of the callers'
    /// own. On this machine's end of the cable those would be the only IPv6 network a machine without another has, and
    /// pasta would copy it into the containers that other tests make meanwhile.
    fn over_ipv6() -> Server {
        let ns = Namespace::new();
        let (here, there) = Namespace::cable();
        let callers = Callers(format!("{here}-callers"));
        // What a killed run with the same id left goes first; mostly there is none, which `ip` says as an error.
        drop(Command::new("ip").args(["netns", "del", &callers.0]).output().unwrap());
        run(&["ip", "netns", "add", &callers.0]);
        run(&["ip", "link", "set", &here, "netns", &callers.0]);
        let calling = ["ip", "netns", "exec", &callers.0];
        run(&[&calling[..], &["ip", "link", "set", &here, "up"]].concat());
        for net in [0, 1] {
            for host in [5, 6] {
                let address = format!("{}/64", outside6(net, host));
                run(&[&calling[..], &["ip", "addr", "add", &address, "dev", &here, "nodad"]].concat());
            }
            let address = format!("{}/64", outside6(net, 1));
            run(&ns.exec(&["ip", "addr", "add", &address, "dev", &there, "nodad"]));
        }
        let other = ns.outside;
        Server::listening(ns, "::", other, Some(callers))
    }

    fn listening(ns: Namespace, at: &str, other: Ipv4Addr, callers: Option<Callers>) -> Server {
        let mut echo = ns.spawn(&["python3", "-c", ECHO, at, "22", "2222", "80", "443", "5432"]);
        let mut ready = String::new();
        BufReader::new(echo.stdout.take().unwrap()).read_line(&mut ready).unwrap();
        assert_eq!(ready, "ready\n");
        Server { ns, echo, other, callers }
    }

    fn load(&self, rules: &str) {
        run(&self.ns.exec(&["nft", rules]));
    }

    fn guard(&self, ports: &[u16]) {
        self.load(&guard_rules(&ports.iter().copied().collect()).unwrap());
    }

    fn block(&self, address: impl Into<IpAddr>, lasts: Duration) {
        self.load(&guard_block(address.into(), lasts));
    }

    /// What `source` hears from each of `ports`.
    fn visit(&self, source: impl Into<IpAddr>, ports: &[u16]) -> String {
        let source = source.into();
        let host = match source {
            IpAddr::V4(_) => IpAddr::V4(self.ns.inside),
            IpAddr::V6(_) => IpAddr::V6(outside6(0, 1)),
        };
        let mut visitor = Command::new(if self.callers.is_some() { "ip" } else { "python3" });
        if let Some(callers) = &self.callers {
            visitor.args(["netns", "exec", &callers.0, "python3"]);
        }
        visitor.args(["-c", VISITOR, &source.to_string(), &host.to_string()]);
        let said = visitor.args(ports.iter().map(u16::to_string)).output().unwrap();
        assert!(said.status.success(), "{}", String::from_utf8_lossy(&said.stderr));
        String::from_utf8_lossy(&said.stdout).trim().to_owned()
    }

    fn listed(&self) -> String {
        let words = self.ns.exec(&["nft", "list", "table", "inet", SSH_GUARD_TABLE]);
        String::from_utf8(Command::new(words[0]).args(&words[1..]).output().unwrap().stdout).unwrap()
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        drop(self.echo.kill());
        drop(self.echo.wait());
    }
}

/// Address `host` in one of two /64s of the test's own, one right after the other.
fn outside6(net: u16, host: u16) -> Ipv6Addr {
    let id = std::process::id();
    let [high, low] = [u16::try_from(id >> 16).unwrap(), u16::try_from(id & 0xffff).unwrap()];
    Ipv6Addr::new(0xfd77, high, low, net, 0, 0, 0, host)
}

/// Sends a word on a connection that is open, and has it come back.
fn echoes(open: &mut TcpStream) -> std::io::Result<()> {
    open.write_all(b"still here")?;
    open.read_exact(&mut [0; 10])
}

#[test]
fn shuts_a_blocked_address_out_of_ssh_alone_and_no_other_address() {
    let server = Server::new();
    server.guard(&SSH);
    assert_eq!(
        server.visit(server.ns.outside, &SSH),
        "answered answered",
        "nobody is blocked by the table alone"
    );
    server.block(server.ns.outside, LONG);
    assert_eq!(server.visit(server.ns.outside, &[22, 2222, 80, 443]), "silent silent answered answered");
    assert_eq!(server.visit(server.other, &SSH), "answered answered");
    // Loaded again, also for other ports, the rules are there once and who is blocked stays so.
    server.guard(&SSH);
    server.guard(&[2222]);
    assert_eq!(server.listed().matches(" drop\n").count(), 2, "{}", server.listed());
    assert_eq!(server.visit(server.ns.outside, &SSH), "answered silent");
    server.load(&guard_removal());
    assert_eq!(server.visit(server.ns.outside, &SSH), "answered answered");
}

#[test]
fn leaves_a_connection_that_was_open_before_also_one_that_was_silent_since_before_the_table() {
    let server = Server::new();
    let open = || {
        let mut open = TcpStream::connect((server.ns.inside, 22)).unwrap();
        open.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        echoes(&mut open).unwrap();
        open
    };
    // No rule here asks the kernel to follow connections, so it has heard of neither of these: only the flags of their
    // packets say that they are open.
    let mut before_the_table = open();
    server.guard(&SSH);
    let mut before_the_block = open();
    server.block(server.ns.outside, LONG);
    assert_eq!(server.visit(server.ns.outside, &[22]), "silent");
    echoes(&mut before_the_block).expect("open before the block");
    echoes(&mut before_the_table).expect("open before the table");
}

/// A server's own rules may tell the kernel not to follow the connections to a port (`notrack`, SYNPROXY).
#[test]
fn shuts_a_blocked_address_out_where_the_kernel_does_not_follow_the_connection() {
    let server = Server::new();
    server.load(
        "table inet raw { chain prerouting { type filter hook prerouting priority raw; tcp dport 22 notrack; }; }",
    );
    server.guard(&SSH);
    server.block(server.ns.outside, LONG);
    assert_eq!(server.visit(server.ns.outside, &SSH), "silent silent");
    assert_eq!(server.visit(server.other, &SSH), "answered answered");
}

#[test]
fn lets_an_address_in_again_by_itself() {
    let server = Server::new();
    server.guard(&SSH);
    server.block(server.ns.outside, LONG);
    assert_eq!(server.visit(server.ns.outside, &[22]), "silent");
    server.block(server.ns.outside, Duration::from_secs(1));
    let limit = Limit::of(Duration::from_secs(30));
    while server.visit(server.ns.outside, &[22]) != "answered" {
        assert!(!limit.is_over(), "still blocked: {}", server.listed());
    }
}

#[test]
fn lets_one_address_in_again_when_told_to_or_all() {
    let server = Server::new();
    server.guard(&SSH);
    server.block(server.ns.outside, LONG);
    server.block(server.other, LONG);
    // Told twice, as of an address whose block ended by itself, it is no error.
    server.load(&guard_unblock(server.ns.outside.into()));
    server.load(&guard_unblock(server.ns.outside.into()));
    assert_eq!(server.visit(server.ns.outside, &[22]), "answered");
    assert_eq!(server.visit(server.other, &[22]), "silent");
    server.load(&guard_unblock_all());
    assert_eq!(server.visit(server.other, &[22]), "answered");
    server.block(server.other, LONG);
    assert_eq!(server.visit(server.other, &[22]), "silent", "the rules are still there");
}

/// As the service does when it starts again. Only the table is looked at, so this needs no IPv6 on the machine.
#[test]
fn blocks_anew_who_was_blocked_before_all_were_let_in() {
    let server = Server::new();
    server.guard(&SSH);
    for _ in 0..2 {
        server.load(&guard_unblock_all());
        assert!(!server.listed().contains("expires"), "{}", server.listed());
        let changes = [
            guard_block(server.ns.outside.into(), LONG),
            guard_block(outside6(0, 5).into(), LONG),
            guard_block(outside6(1, 5).into(), LONG),
        ];
        server.load(&changes.concat());
        assert_eq!(server.listed().matches("expires").count(), 3, "{}", server.listed());
    }
    server.load(&[guard_unblock(outside6(0, 5).into()), guard_block(outside6(1, 5).into(), LONG)].concat());
    assert_eq!(server.listed().matches("expires").count(), 2, "{}", server.listed());
}

#[test]
fn shuts_out_the_whole_64_of_an_ipv6_address_and_not_the_next() {
    let server = Server::over_ipv6();
    server.guard(&SSH);
    server.block(outside6(0, 5), LONG);
    assert_eq!(server.visit(outside6(0, 5), &[22, 2222, 80]), "silent silent answered");
    assert_eq!(server.visit(outside6(0, 6), &SSH), "silent silent", "another address of the same /64");
    assert_eq!(server.visit(outside6(1, 5), &SSH), "answered answered", "the next /64");
    server.load(&guard_unblock(outside6(0, 6).into()));
    assert_eq!(server.visit(outside6(0, 5), &SSH), "answered answered", "let in as its /64 too");
}

#[test]
fn holds_beside_the_lockdown_of_a_server_weft_made() {
    let server = Server::new();
    server.load(&lockdown_rules(LOCKDOWN_TABLE, "80", "443"));
    server.guard(&[22]);
    server.block(server.ns.outside, LONG);
    assert_eq!(server.visit(server.ns.outside, &[22, 80, 443, 5432]), "silent answered answered silent");
    assert_eq!(server.visit(server.other, &[22, 80, 443, 5432]), "answered answered answered silent");
}
