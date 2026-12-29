//! A server Weft made lets nothing reach it but SSH and its router (decision 0108). The rules its install loads are
//! loaded here in a network namespace of the test's own, joined to this machine by a pair of virtual cables, never
//! on this machine's own network: then the namespace is asked from outside, the way a visitor's packets arrive, and
//! asks out itself, the way an agent calls its control plane. And sshd and apt read the settings it writes as meant.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream, UdpSocket};
use std::process::{Child, Command, Stdio};
use std::time::Duration;

use weft_domain::ssh::keys_only::{KEYS_ONLY, KEYS_ONLY_FILE, SshdSettings};
use weft_domain::{LOCKDOWN_TABLE, SECURITY_UPDATES, SSH_BY_KEY, lockdown_rules};
use weft_testkit::TempDir;

/// Listens on each port it is given, on every address, and answers each connection with "hi".
const LISTENER: &str = "\
import socket, sys, threading
def serve(s):
    while True:
        c, _ = s.accept(); c.sendall(b'hi'); c.close()
for port in sys.argv[1:]:
    s = socket.socket(); s.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
    s.bind(('0.0.0.0', int(port))); s.listen()
    threading.Thread(target=serve, args=(s,), daemon=True).start()
print('ready', flush=True)
sys.stdin.read()
";

/// Calls out from the namespace: a TCP connection read to its end, then a datagram and its answer, sent up to 3 times
/// as one may be lost.
const CALLER: &str = "\
import socket, sys
host, tcp, udp = sys.argv[1], int(sys.argv[2]), int(sys.argv[3])
c = socket.create_connection((host, tcp), timeout=3); said = c.recv(16); c.close()
u = socket.socket(socket.AF_INET, socket.SOCK_DGRAM); u.settimeout(3)
for last in (False, False, True):
    u.sendto(b'?', (host, udp))
    try:
        told = u.recvfrom(16)[0]; break
    except TimeoutError:
        if last: raise
print(said.decode() + ' ' + told.decode())
";

/// A network namespace of the test's own, joined to this machine; it goes, and its cable with it, however the
/// test ends.
pub(crate) struct Namespace {
    name: String,
    pub(crate) outside: Ipv4Addr,
    pub(crate) inside: Ipv4Addr,
}

impl Namespace {
    pub(crate) fn new() -> Namespace {
        let id = std::process::id();
        let name = format!("weft-lock-{id}");
        // A /30 of its own in 10.231.0.0/16, for tests that run at once.
        let base = (id % 16_000) * 4;
        let [third, fourth] = [u8::try_from(base / 256).unwrap(), u8::try_from(base % 256).unwrap()];
        let ns = Namespace {
            outside: Ipv4Addr::new(10, 231, third, fourth + 1),
            inside: Ipv4Addr::new(10, 231, third, fourth + 2),
            name,
        };
        let (here, there) = Namespace::cable();
        // What a killed run with the same id left goes first, the cable by itself: one goes with its namespace only some
        // time after `ip` has answered. Mostly there is neither, which `ip` says as an error.
        for left in [["link", "del", &here], ["netns", "del", &ns.name]] {
            drop(Command::new("ip").args(left).output().unwrap());
        }
        for step in [
            vec!["ip", "netns", "add", &ns.name],
            vec!["ip", "link", "add", &here, "type", "veth", "peer", "name", &there],
            vec!["ip", "link", "set", &there, "netns", &ns.name],
            vec!["ip", "addr", "add", &format!("{}/30", ns.outside), "dev", &here],
            vec!["ip", "link", "set", &here, "up"],
        ] {
            run(&step);
        }
        for step in [
            vec!["ip", "addr", "add", &format!("{}/30", ns.inside), "dev", &there],
            vec!["ip", "link", "set", &there, "up"],
            vec!["ip", "link", "set", "lo", "up"],
        ] {
            run(&ns.exec(&step));
        }
        ns
    }

    /// The names of the cable's two ends: the one on this machine, and the one in the namespace.
    pub(crate) fn cable() -> (String, String) {
        let id = std::process::id();
        (format!("wl{id}a"), format!("wl{id}b"))
    }

    pub(crate) fn exec<'a>(&'a self, words: &[&'a str]) -> Vec<&'a str> {
        [vec!["ip", "netns", "exec", self.name.as_str()], words.to_vec()].concat()
    }

    pub(crate) fn spawn(&self, words: &[&str]) -> Child {
        let words = self.exec(words);
        Command::new(words[0]).args(&words[1..]).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap()
    }
}

impl Drop for Namespace {
    fn drop(&mut self) {
        drop(Command::new("ip").args(["netns", "del", &self.name]).status());
    }
}

pub(crate) fn run(words: &[&str]) {
    let ran = Command::new(words[0]).args(&words[1..]).output().unwrap_or_else(|e| panic!("{words:?}: {e}"));
    assert!(ran.status.success(), "{words:?}: {}", String::from_utf8_lossy(&ran.stderr));
}

/// What a visitor connecting to `port` is told, or nothing when the connection is refused or never answered.
fn answer(at: Ipv4Addr, port: u16) -> Option<String> {
    let mut stream =
        TcpStream::connect_timeout(&SocketAddr::from((at, port)), Duration::from_millis(700)).ok()?;
    stream.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
    let mut said = String::new();
    stream.read_to_string(&mut said).ok()?;
    Some(said)
}

/// The machine gives a process id again, so a run that was killed may have left its namespace under this one's name,
/// with one end of its cable in it and the other on this machine.
#[test]
fn makes_its_namespace_where_a_killed_run_left_one() {
    std::mem::forget(Namespace::new());
    let ns = Namespace::new();
    let addresses = ns.exec(&["ip", "-o", "-4", "addr", "show", "scope", "global"]);
    let said = Command::new(addresses[0]).args(&addresses[1..]).output().unwrap();
    let said = String::from_utf8_lossy(&said.stdout);
    assert_eq!(said.lines().count(), 1, "one cable, its own: {said}");
    assert!(said.contains(&format!(" {}/30 ", ns.inside)), "{said}");
}

#[test]
fn lets_nothing_reach_the_server_but_ssh_and_its_routers_ports() {
    let ns = Namespace::new();
    // The router took 8080 and 8443 here, as it does where something else holds 80 and 443.
    let mut nft = ns.spawn(&["nft", "-f", "-"]);
    nft.stdin.take().unwrap().write_all(lockdown_rules(LOCKDOWN_TABLE, "8080", "8443").as_bytes()).unwrap();
    assert!(nft.wait().unwrap().success(), "the rules load");
    let ports = ["22", "8080", "8443", "80", "443", "25000", "5432"];
    let mut listener = ns.spawn(&[&["python3", "-c", LISTENER], &ports[..]].concat());
    let mut ready = String::new();
    BufReader::new(listener.stdout.take().unwrap()).read_line(&mut ready).unwrap();
    assert_eq!(ready, "ready\n");

    let reached: Vec<_> = ports.iter().filter(|p| answer(ns.inside, p.parse().unwrap()).is_some()).collect();
    assert_eq!(reached, [&"22", &"8080", &"8443"], "only SSH and the router's ports answer a visitor");

    // On the server itself, the router reaches an app's port over loopback.
    let inside = ns.exec(&[
        "python3",
        "-c",
        "import socket; print(socket.create_connection(('127.0.0.1', 25000)).recv(2).decode())",
    ]);
    let said = Command::new(inside[0]).args(&inside[1..]).output().unwrap();
    assert_eq!(String::from_utf8_lossy(&said.stdout), "hi\n", "{}", String::from_utf8_lossy(&said.stderr));

    // What the server asks for is answered: its agent's calls, the packages it fetches, the names it looks up.
    let tcp = TcpListener::bind((ns.outside, 0)).unwrap();
    let udp = UdpSocket::bind((ns.outside, 0)).unwrap();
    let (tcp_port, udp_port) = (tcp.local_addr().unwrap().port(), udp.local_addr().unwrap().port());
    let answers = std::thread::spawn(move || {
        let (mut stream, _) = tcp.accept().unwrap();
        stream.write_all(b"called").unwrap();
        drop(stream);
        let mut buffer = [0; 16];
        // The first is lost, as a datagram may be.
        udp.recv_from(&mut buffer).unwrap();
        let (_, from) = udp.recv_from(&mut buffer).unwrap();
        udp.send_to(b"answered", from).unwrap();
    });
    let caller = ns.exec(&["python3", "-c", CALLER]);
    let (host, tcp_port, udp_port) = (ns.outside.to_string(), tcp_port.to_string(), udp_port.to_string());
    let said =
        Command::new(caller[0]).args(&caller[1..]).args([&host, &tcp_port, &udp_port]).output().unwrap();
    assert_eq!(
        String::from_utf8_lossy(&said.stdout),
        "called answered\n",
        "{}",
        String::from_utf8_lossy(&said.stderr)
    );
    answers.join().unwrap();
    drop(listener.kill());
    drop(listener.wait());
}

/// What a real sshd says its settings are, with `drop_in` in a file of that `name`, which its own file includes before
/// it says `own`, as Ubuntu's does.
fn sshd_says(name: &str, drop_in: &str, own: &str) -> Vec<String> {
    let dir = TempDir::new("lockdown-sshd");
    let key = dir.path().join("host-key");
    // A host key for this test alone, made now and gone with the folder.
    run(&["ssh-keygen", "-q", "-t", "ed25519", "-N", "", "-f", &key.to_string_lossy()]);
    std::fs::create_dir(dir.path().join("sshd_config.d")).unwrap();
    std::fs::write(dir.path().join("sshd_config.d").join(name), drop_in).unwrap();
    let main = dir.path().join("sshd_config");
    std::fs::write(
        &main,
        format!("Include {}/sshd_config.d/*.conf\nHostKey {}\n{own}", dir.path().display(), key.display()),
    )
    .unwrap();
    std::fs::create_dir_all("/run/sshd").unwrap();
    let said = Command::new("sshd").arg("-T").arg("-f").arg(&main).output().unwrap();
    assert!(said.status.success(), "{}", String::from_utf8_lossy(&said.stderr));
    String::from_utf8_lossy(&said.stdout).lines().map(ToOwned::to_owned).collect()
}

#[test]
fn sshd_takes_the_drop_in_over_what_its_own_file_says() {
    let lax =
        "PasswordAuthentication yes\nKbdInteractiveAuthentication yes\nPermitRootLogin yes\nMaxAuthTries 6\n";
    let said = sshd_says("00-weft.conf", SSH_BY_KEY, lax);
    for setting in [
        "passwordauthentication no",
        "kbdinteractiveauthentication no",
        "permitemptypasswords no",
        "maxauthtries 3",
        "x11forwarding no",
        "allowagentforwarding no",
        "allowtcpforwarding no",
    ] {
        assert!(said.iter().any(|l| l == setting), "sshd does not say {setting:?}");
    }
    // Root signs in by key alone, which OpenSSH spells either way.
    let root = said.iter().find(|l| l.starts_with("permitrootlogin ")).unwrap();
    assert!(
        ["permitrootlogin without-password", "permitrootlogin prohibit-password"].contains(&root.as_str()),
        "{root}"
    );
}

/// What `weft-ssh-keys-only on` writes on a server its owner connected (decision 2034) turns passwords off and leaves
/// everything else as the owner has it: above all, root stays out where they shut it out.
#[test]
fn sshd_takes_no_passwords_and_keeps_every_other_setting_of_the_owners() {
    let own = |root: &str| {
        format!(
            "PasswordAuthentication yes\nKbdInteractiveAuthentication yes\nPermitEmptyPasswords yes\n\
             PermitRootLogin {root}\nMaxAuthTries 9\nX11Forwarding yes\nAllowTcpForwarding yes\n"
        )
    };
    let file = std::path::Path::new(KEYS_ONLY_FILE).file_name().unwrap().to_str().unwrap();
    for root in ["no", "forced-commands-only", "yes"] {
        let before = sshd_says(file, "", &own(root));
        let after = sshd_says(file, KEYS_ONLY, &own(root));
        assert!(after.contains(&format!("permitrootlogin {root}")), "{after:?}");
        let changed: Vec<_> =
            after.iter().filter(|line| !before.contains(line) && !line.starts_with("hostkey ")).collect();
        assert_eq!(
            changed,
            ["passwordauthentication no", "kbdinteractiveauthentication no", "permitemptypasswords no"]
        );
        assert!(SshdSettings::read(&before.join("\n")).unwrap().passwords);
        assert!(!SshdSettings::read(&after.join("\n")).unwrap().passwords);
    }
}

#[test]
fn apt_reads_daily_security_updates_without_a_restart() {
    let dir = TempDir::new("lockdown-apt");
    let file = dir.path().join("52weft-upgrades");
    std::fs::write(&file, SECURITY_UPDATES).unwrap();
    let said = Command::new("apt-config").arg("-c").arg(&file).arg("dump").output().unwrap();
    assert!(said.status.success(), "{}", String::from_utf8_lossy(&said.stderr));
    let said = String::from_utf8_lossy(&said.stdout);
    for setting in [
        "APT::Periodic::Update-Package-Lists \"1\";",
        "APT::Periodic::Unattended-Upgrade \"1\";",
        "Unattended-Upgrade::Automatic-Reboot \"false\";",
    ] {
        assert!(said.lines().any(|l| l == setting), "apt does not read {setting}");
    }
}
