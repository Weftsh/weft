//! The real Caddy, of the version weft.sh runs, with the repository's Caddyfile, in front of a stand-in control plane
//! that is away, comes back, or drops what it read (#328). Each test has a loopback address of its own, so the ports are
//! the Caddyfile's. A Mac has only 127.0.0.1, so there they run one after the other.

use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread;
use std::time::{Duration, Instant};

use super::sandbox::{repo_root, temp_dir};

/// weft.sh's (its deploys' logs), which `.github/workflows/ci.yml` installs.
const CADDY: &str = "2.6.";
const APP: &str = "app.weft.sh";
const UPLOAD: &str = "/v1/projects/shop/uploads/upl_1";
/// The names that reach the control plane, each with a path it passes on.
const NAMES: [(&str, &str); 3] =
    [(APP, "/v1/projects"), ("mcp.weft.sh", "/v1/mcp"), ("weft.sh", "/api/tools/vps-size")];

/// What the control plane says of every answer itself, where nothing of ours is in front of it (`page_policy::guard`).
const ITS_OWN: &str = "Strict-Transport-Security: max-age=63072000\r\nX-Content-Type-Options: nosniff\r\n";

/// What Caddy logs once it has cleaned its storage, which it does on every start.
const CLEANED: &str = "\"msg\":\"finished cleaning storage units\"";

/// `text` with each https site's certificate made when a visitor first asks for it, not as Caddy starts. Caddy cleans its
/// storage then, at the same time, and deletes the folder of a certificate whose key is not in it yet: saving the key
/// fails, and Caddy tries again after 60 seconds (#677). So `Front::start` asks once the cleaning is over.
fn made_when_asked(text: &str) -> String {
    let with = |line: &str| match line.starts_with("https://") && line.ends_with(" {") {
        true => format!("{line}\n\ttls {{\n\t\ton_demand\n\t}}\n"),
        false => format!("{line}\n"),
    };
    text.lines().map(with).collect()
}

/// Whether Caddy's `log` says that `name`'s certificate was made because a visitor asked, after the cleaning was over.
fn made_after_cleaning(log: &str, name: &str) -> bool {
    let Some((during, after)) = log.split_once(CLEANED) else { return false };
    let asked = |line: &str| {
        line.contains("\"logger\":\"tls.on_demand\"") && line.contains(&format!("\"server_name\":\"{name}\""))
    };
    // `tls.obtain` makes one, `tls.on_demand` was asked for one.
    !during.contains("\"logger\":\"tls.o") && after.lines().any(asked)
}

fn caddyfile() -> String {
    std::fs::read_to_string(repo_root().join(".github/deploy/Caddyfile")).expect("the Caddyfile")
}

/// The one address a Mac has, once no other test has it. Until the process ends, which is the test's (cargo-nextest):
/// its stand-in control plane listens until then.
fn the_macs_address() -> String {
    static HELD: OnceLock<std::fs::File> = OnceLock::new();
    HELD.get_or_init(|| {
        let lock = std::fs::File::create(std::env::temp_dir().join("weft-caddy-tests.lock")).expect("a lock");
        lock.lock().expect("the lock");
        lock
    });
    "127.0.0.1".to_owned()
}

/// Caddy, running until dropped.
struct Front {
    caddy: Child,
    address: String,
    dir: PathBuf,
}

impl Front {
    /// Runs `text` with certificates of its own in place of Let's Encrypt's, at an address of its own.
    fn start(text: &str) -> Self {
        let version = Command::new("caddy").arg("version").output().map(|out| out.stdout).unwrap_or_default();
        let version = String::from_utf8_lossy(&version).trim().to_owned();
        assert!(
            version.trim_start_matches('v').starts_with(CADDY),
            "this needs `caddy` {CADDY}x on the PATH, as weft.sh runs, and found `{version}`: see `caddy` in \
             docs/working/commands.md"
        );
        static NEXT: AtomicU8 = AtomicU8::new(1);
        let [_, _, high, low] = std::process::id().to_be_bytes();
        let address = if cfg!(target_os = "macos") {
            the_macs_address()
        } else {
            format!("127.{}.{high}.{low}", NEXT.fetch_add(1, Ordering::Relaxed))
        };
        let dir = temp_dir("caddy");
        let own = format!(
            "{{\n\tadmin off\n\tlocal_certs\n\tskip_install_trust\n\tstorage file_system {}\n",
            dir.display()
        );
        let text = made_when_asked(text).replacen("{\n", &own, 1).replace("127.0.0.1", &address);
        std::fs::write(dir.join("Caddyfile"), text).expect("write the Caddyfile");
        let log = std::fs::File::create(dir.join("log")).expect("Caddy's log");
        let caddy = Command::new("caddy")
            .args(["run", "--adapter", "caddyfile", "--config"])
            .arg(dir.join("Caddyfile"))
            .env("HOME", &dir)
            .stdout(Stdio::null())
            .stderr(log)
            .spawn()
            .expect("run caddy");
        let mut front = Self { caddy, address, dir };
        front.wait_for("end of the cleaning", |front| front.log().contains(CLEANED));
        for (name, _) in NAMES {
            // Asked for a site there is none of, so that nothing is passed on.
            front.wait_for(name, |front| {
                let mut curl = front.curl(name, "/");
                curl.args(["-H", "Host: nobodys.test"]).output().expect("run curl").status.success()
            });
            let log = front.log();
            assert!(
                made_after_cleaning(&log, name),
                "{name}'s certificate was not made after the cleaning: {log}"
            );
        }
        front
    }

    fn log(&self) -> String {
        std::fs::read_to_string(self.dir.join("log")).unwrap_or_default()
    }

    fn wait_for(&mut self, what: &str, is_there: impl Fn(&Self) -> bool) {
        let since = Instant::now();
        while !is_there(self) {
            let over = self.caddy.try_wait().expect("caddy's status").is_some();
            assert!(!over && since.elapsed() < Duration::from_secs(10), "no {what}: {}", self.log());
            thread::sleep(Duration::from_millis(20));
        }
    }

    fn curl(&self, name: &str, path: &str) -> Command {
        let mut curl = Command::new("curl");
        curl.args(["-sk", "--noproxy", "*", "--max-time", "60", "-o", "/dev/null", "-w", "%{http_code}"])
            .args(["--resolve", &format!("{name}:4443:{}", self.address)])
            .arg(format!("https://{name}:4443{path}"));
        curl
    }

    /// The status `method` is answered with. A body goes with its length, or in `chunks` of no said length.
    fn ask(&self, (method, name, path): (&str, &str, &str), body: &[u8], chunks: bool) -> String {
        let mut curl = self.curl(name, path);
        curl.args(["-X", method]);
        if !body.is_empty() {
            curl.args(["-H", "Expect:", "--data-binary", "@-"]);
        }
        if chunks {
            curl.args(["--http1.1", "-H", "Transfer-Encoding: chunked"]);
        }
        let mut curl = curl.stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().expect("run curl");
        curl.stdin.take().expect("curl's input").write_all(body).expect("send the body");
        String::from_utf8(curl.wait_with_output().expect("curl's answer").stdout).expect("a status")
    }
}

impl Drop for Front {
    fn drop(&mut self) {
        let _ = self.caddy.kill();
        let _ = self.caddy.wait();
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// What arrived, as `METHOD host path`, with each body that came with it.
type Arrived = Arc<Mutex<BTreeMap<String, Vec<Vec<u8>>>>>;

/// Listens where the Caddyfile says the control plane does. It answers 200, or reads a request and drops it.
fn control_plane(front: &Front, answers: bool) -> Arrived {
    let listener = TcpListener::bind((front.address.as_str(), 4700)).expect("the control plane's port");
    let arrived = Arrived::default();
    let all = Arc::clone(&arrived);
    thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let all = Arc::clone(&all);
            thread::spawn(move || serve(stream, &all, answers));
        }
    });
    arrived
}

fn serve(mut stream: TcpStream, arrived: &Arrived, answers: bool) -> Option<()> {
    let mut reader = BufReader::new(stream.try_clone().ok()?);
    let line = |reader: &mut BufReader<TcpStream>| {
        let mut line = String::new();
        reader.read_line(&mut line).ok().map(|_| line.trim_end().to_owned())
    };
    let first = line(&mut reader)?;
    let (mut host, mut length, mut chunked) = (String::new(), 0, false);
    loop {
        let header = line(&mut reader)?.to_lowercase();
        match header.split_once(": ") {
            Some(("host", name)) => host = name.trim_end_matches(":4443").to_owned(),
            Some(("content-length", bytes)) => length = bytes.parse().ok()?,
            Some(("transfer-encoding", _)) => chunked = true,
            Some(_) => {}
            None => break,
        }
    }
    let mut body = Vec::new();
    if chunked {
        loop {
            let size = u64::from_str_radix(&line(&mut reader)?, 16).ok()?;
            (&mut reader).take(size).read_to_end(&mut body).ok()?;
            line(&mut reader)?;
            if size == 0 {
                break;
            }
        }
    } else {
        // One that is cut short is kept as it came, for a test to see.
        let _ = (&mut reader).take(length).read_to_end(&mut body);
    }
    let health = first.starts_with("GET /healthz ");
    if !health {
        let asked = first.trim_end_matches(" HTTP/1.1").replacen(' ', &format!(" {host} "), 1);
        arrived.lock().ok()?.entry(asked).or_default().push(body);
    }
    if health || answers {
        let answer = format!("HTTP/1.1 200 OK\r\n{ITS_OWN}Content-Length: 2\r\nConnection: close\r\n\r\nok");
        stream.write_all(answer.as_bytes()).ok()?;
    }
    Some(())
}

/// Writes of one length sent at once: where Caddy mixed up the bodies it held, one arrived whole with another's.
#[test]
fn what_is_asked_while_the_control_plane_restarts_waits_and_arrives_once_and_whole() {
    let front = Front::start(&caddyfile());
    let mut asked: Vec<(&str, &str, String, Vec<u8>)> = Vec::new();
    for (name, path) in NAMES {
        asked.push(("GET", name, format!("{path}?read"), Vec::new()));
        asked.push(("POST", name, format!("{path}?large"), vec![b'x'; 1_500_000]));
        asked
            .extend((10..18).map(|n| ("POST", name, format!("{path}?{n}"), format!("{{\"n\":{n}}}").into())));
    }
    asked.push(("PUT", APP, UPLOAD.to_owned(), vec![b'z'; 3_000_000]));
    let (statuses, arrived) = thread::scope(|scope| {
        let waiting: Vec<_> = asked
            .iter()
            .map(|(method, name, path, body)| {
                scope.spawn(|| front.ask((*method, *name, path.as_str()), body, false))
            })
            .collect();
        // The restart itself: nothing listens meanwhile.
        thread::sleep(Duration::from_secs(2));
        let arrived = control_plane(&front, true);
        let statuses: Vec<String> = waiting.into_iter().map(|one| one.join().expect("an answer")).collect();
        (statuses, arrived)
    });
    let arrived = arrived.lock().unwrap();
    for ((method, name, path, body), status) in asked.iter().zip(&statuses) {
        let bodies = arrived.get(&format!("{method} {name} {path}")).map_or(&[][..], Vec::as_slice);
        assert_eq!(status, "200", "{method} {name}{path}");
        assert!(
            bodies == [body.clone()],
            "{method} {name}{path} arrived {} times, or not whole",
            bodies.len()
        );
    }
    assert_eq!(arrived.len(), asked.len(), "nothing else arrived: {:?}", arrived.keys());
}

#[test]
fn what_the_control_plane_read_and_dropped_is_not_sent_again() {
    let front = Front::start(&caddyfile());
    let arrived = control_plane(&front, false);
    for (name, path) in NAMES {
        for (method, body) in [("POST", &b"{\"a\":1}"[..]), ("GET", b"")] {
            assert_eq!(front.ask((method, name, path), body, false), "502", "{method} {name}");
            let arrived = arrived.lock().unwrap();
            assert_eq!(arrived[&format!("{method} {name} {path}")], [body], "{method} {name}");
        }
    }
}

/// How much is too much is the control plane's to say, so a large body reaches it whole, its length said or not.
#[test]
fn a_large_body_reaches_the_control_plane_as_it_was_sent() {
    let front = Front::start(&caddyfile());
    let arrived = control_plane(&front, true);
    let large = vec![b'z'; 3_000_000];
    for (asked, chunks) in [(("PUT", APP, UPLOAD), false), (("POST", APP, "/v1/projects"), true)] {
        assert_eq!(front.ask(asked, &large, chunks), "200", "{asked:?}");
        let (method, name, path) = asked;
        assert!(arrived.lock().unwrap()[&format!("{method} {name} {path}")] == [large.clone()], "{asked:?}");
    }
}

/// The wait is cut to 2 seconds here, so that nobody waits for the test; what the Caddyfile says is held to its bounds.
#[test]
fn a_control_plane_that_is_down_for_good_is_a_502_after_a_bounded_wait() {
    let text = caddyfile();
    let waits: Vec<&str> =
        text.lines().filter_map(|line| line.trim_start().strip_prefix("lb_try_duration ")).collect();
    let [wait] = waits.as_slice() else { panic!("one wait for all: {waits:?}") };
    let seconds: u64 = wait.strip_suffix('s').and_then(|n| n.parse().ok()).expect("seconds");
    assert!((20..=60).contains(&seconds), "longer than a restart, and no caller held for ever: {wait}");

    let front = Front::start(&text.replace(&format!("lb_try_duration {wait}"), "lb_try_duration 2s"));
    thread::scope(|scope| {
        for (name, path) in NAMES {
            let front = &front;
            scope.spawn(move || {
                let since = Instant::now();
                assert_eq!(front.ask(("POST", name, path), b"{}", false), "502", "{name}");
                let took = since.elapsed();
                assert!(took >= Duration::from_secs(2) && took < Duration::from_secs(15), "{name}: {took:?}");
            });
        }
    });
}

/// From the run of CI that this stopped (#677): two certificates were asked for before the cleaning was over, and the
/// third after it, though by Caddy itself, which nothing holds to that order.
const TIDIED_AWAY: &str = r#"
{"level":"info","ts":1798084774.1810994,"logger":"tls.obtain","msg":"acquiring lock","identifier":"app.weft.sh"}
{"level":"info","ts":1798084774.1827872,"logger":"tls.obtain","msg":"acquiring lock","identifier":"mcp.weft.sh"}
{"level":"info","ts":1798084774.1883035,"msg":"[INFO] Deleting certificates/local/app.weft.sh because key is empty"}
{"level":"info","ts":1798084774.1905825,"logger":"tls","msg":"finished cleaning storage units"}
{"level":"info","ts":1798084774.1906958,"logger":"tls.obtain","msg":"acquiring lock","identifier":"weft.sh"}
"#;

#[test]
fn a_certificate_asked_for_before_the_cleaning_is_over_is_seen_in_caddys_log() {
    for (name, _) in NAMES {
        assert!(!made_after_cleaning(TIDIED_AWAY, name), "{name}");
    }
    let cleaned =
        r#"{"level":"info","ts":1798090635.3183246,"logger":"tls","msg":"finished cleaning storage units"}"#;
    let asked = r#"{"level":"info","ts":1798090636.3149107,"logger":"tls.on_demand","msg":"obtaining new certificate","remote_ip":"127.0.0.1","remote_port":"36610","server_name":"app.weft.sh"}"#;
    assert!(made_after_cleaning(&format!("{cleaned}\n{asked}\n"), APP));
    assert!(!made_after_cleaning(&format!("{asked}\n{cleaned}\n"), APP), "asked too early");
    assert!(!made_after_cleaning(&format!("{cleaned}\n{asked}\n"), "weft.sh"), "another's");
    assert!(!made_after_cleaning(asked, APP), "not cleaned yet");
}

#[path = "deploy_scripts_headers_tests.rs"]
mod headers;
