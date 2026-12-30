//! The router's own lines as the agent beside it gets them, from the real binary under real requests (decision 1336):
//! nothing of a visitor's or an app's is in what is sent, and no answer waits for the agent.
#![cfg(test)]

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::os::unix::net::{UnixDatagram, UnixListener};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::time::Duration;

use serde_json::{Value, json};
use weft_contracts::{AGENT_SOCKET, LINES_SOCKET, RouterLine};
use weft_domain::log_line::{FieldValue, LeavingLine, LogLine};
use weft_testkit::TempDir;
use weft_testkit::time_that_ran::Limit;

const SOON: Duration = Duration::from_secs(20);

/// The router on the builds in `data`, stopped once dropped, and what it says in its journal.
struct Router(Child, SocketAddr);

impl Drop for Router {
    fn drop(&mut self) {
        let _gone = self.0.kill().and_then(|()| self.0.wait());
    }
}

impl Router {
    fn on(data: &Path) -> Self {
        let journal = std::fs::File::create(data.join("journal")).unwrap();
        let router = Command::new(env!("CARGO_BIN_EXE_weft-router"))
            .env("WEFT_DATA_DIR", data)
            .env("WEFT_ROUTER_LISTEN", "127.0.0.1:0")
            .env("WEFT_TRUSTED_PROXIES", "127.0.0.1/32")
            .env_remove("INVOCATION_ID")
            .env_remove("NOTIFY_SOCKET")
            .env_remove("WEFT_ROUTER_TLS_LISTEN")
            .stdin(Stdio::null())
            .stderr(journal)
            .spawn()
            .unwrap();
        let mut router = Self(router, "127.0.0.1:0".parse().unwrap());
        let limit = Limit::of(SOON);
        loop {
            let said = std::fs::read_to_string(data.join("journal")).unwrap();
            let at = said.split("HTTP address=").nth(1).and_then(|rest| rest.split_once(' '));
            if let Some((address, _)) = at {
                router.1 = address.parse().unwrap();
                return router;
            }
            assert!(!limit.is_over(), "the router never listened: {said}");
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    /// What it answers a request for the app at `host`, with a mark in each part of it.
    fn asked_for(&self, host: &str) -> String {
        let mut stream = TcpStream::connect(self.1).unwrap();
        stream.set_read_timeout(Some(SOON)).unwrap();
        let ask = format!(
            "GET /zpath?zquery=1 HTTP/1.1\r\nHost: {host}\r\nCookie: zcookie=1\r\nX-Secret: zheader\r\n\
             X-Forwarded-For: 203.0.113.77\r\nConnection: close\r\n\r\n"
        );
        stream.write_all(ask.as_bytes()).unwrap();
        let mut answer = String::new();
        stream.read_to_string(&mut answer).expect("an answer");
        answer
    }
}

/// Where the agent answers the router's hello, without which no app is asked anything.
fn hello(data: &Path) {
    let listener = UnixListener::bind(data.join(AGENT_SOCKET)).unwrap();
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let mut asked = String::new();
            let _read = BufReader::new(&stream).read_line(&mut asked);
            let _gone = (&stream).write_all(b"{\"answer\":\"hello\",\"frozen\":[]}\n");
        }
    });
}

/// An app that answers what is no HTTP.
fn an_app_that_babbles() -> SocketAddr {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    std::thread::spawn(move || {
        for mut stream in listener.incoming().flatten() {
            let mut asked = [0; 1024];
            let _read = stream.read(&mut asked);
            let _gone = stream.write_all(b"HTTP/1.1 zanswer zanswer\r\nzanswer\r\n\r\n");
        }
    });
    address
}

/// Three builds in `data`: `gone` is an app nobody listens for, `babbles` one that answers no HTTP, and `routes` one
/// with a route that cannot be read.
fn builds(data: &Path) {
    // Port 1 is nobody's.
    let nobody = SocketAddr::from(([127, 0, 0, 1], 1));
    let route = |name: &str| {
        json!({"host": format!("{name}.zhost.com"), "project": format!("prj_{name}"), "revision": "rev_1",
            "environment": "production"})
    };
    let apps = [("gone", nobody), ("babbles", an_app_that_babbles()), ("routes", nobody)];
    let bad = json!({"Route": {"src": "/zpattern(", "dest": "/x", "headers": [], "status": null, "methods": [],
        "continue_after": false}});
    for (name, _) in apps {
        let folder = data.join(format!("builds/prj_{name}"));
        std::fs::create_dir_all(folder.join("rev_1")).unwrap();
        let output = if name == "routes" { json!({"routes": [bad], "functions": []}) } else { Value::Null };
        let spec = json!({
            "source": "Procfile", "build": {"output_directory": null, "env": {}},
            "services": [{"name": "web", "command": "true", "kind": "Web"}],
            "redirects": [], "rewrites": [], "headers": [], "output": output,
            "url_style": {"clean_urls": false, "trailing_slash": null},
            "crons": [], "functions": [], "images": null,
            "branches": {"ignore_command": null, "deployments_enabled": true, "per_branch": {}},
            "warnings": []
        });
        std::fs::write(folder.join("rev_1.deploy.json"), spec.to_string()).unwrap();
    }
    let upstreams: serde_json::Map<String, Value> =
        apps.iter().map(|(name, at)| (format!("prj_{name}/rev_1"), json!(at.to_string()))).collect();
    std::fs::write(data.join("upstreams.json"), json!({ "upstreams": upstreams }).to_string()).unwrap();
    let routes = json!({"routes": apps.map(|(name, _)| route(name))});
    std::fs::write(data.join("routes.json"), routes.to_string()).unwrap();
    hello(data);
}

#[test]
fn nothing_of_a_visitors_or_an_apps_is_in_a_line_that_is_sent() {
    let dir = TempDir::new("router-lines-markers");
    let data = dir.path();
    builds(data);
    let agent = UnixDatagram::bind(data.join(LINES_SOCKET)).unwrap();
    agent.set_read_timeout(Some(Duration::from_secs(1))).unwrap();
    let router = Router::on(data);
    // The socket holds few lines where nobody reads, so each is read before the next is made.
    let mut sent = Vec::new();
    let mut read = || {
        let mut datagram = vec![0; 64 * 1024];
        while let Ok(length) = agent.recv(&mut datagram) {
            sent.push(RouterLine::read(&datagram[..length]).map(LogLine::leaving).expect("a line"));
        }
    };
    // The last has neither the page nor a function for it.
    for (name, status) in [("gone", 502), ("babbles", 502), ("routes", 404)] {
        let answer = router.asked_for(&format!("{name}.zhost.com"));
        assert!(answer.starts_with(&format!("HTTP/1.1 {status}")), "{name}: {answer}");
        read();
    }

    let of = |project: &str, message: &str| {
        let project = ("project", FieldValue::Text(project.to_owned()));
        let found = |line: &&LeavingLine| line.message() == message && line.fields().contains(&project);
        sent.iter().find(found).unwrap_or_else(|| panic!("no {message:?} of {project:?}: {sent:?}"))
    };
    for project in ["prj_gone", "prj_babbles"] {
        let line = of(project, "an app did not answer");
        assert!(line.fields().contains(&("revision", FieldValue::Text("rev_1".to_owned()))), "{line:?}");
        assert!(line.fields().iter().any(|(name, _)| *name == "error"), "{line:?}");
    }
    // A name with a dot in it is taken for a host's.
    of("prj_routes", "a route in .vercel/output/[host] is left out");
    let (all, journal) = (format!("{sent:?}"), std::fs::read_to_string(data.join("journal")).unwrap());
    let at = data.display().to_string();
    for mark in ["zhost", "zpattern", "127.0.0.1", &at] {
        assert!(journal.contains(mark), "{mark} is not in the journal, so this shows nothing: {journal}");
        assert!(!all.contains(mark), "{mark} was sent: {all}");
    }
    for mark in ["zpath", "zquery", "zcookie", "zheader", "203.0.113.77", "zanswer"] {
        assert!(!all.contains(mark), "{mark} was sent: {all}");
    }
}

/// `specs/tla/RouterLines.tla`, `RoutersGoOn`: each request here makes a line, on the thread that answers it.
#[test]
fn an_agent_that_reads_nothing_or_is_gone_holds_up_no_answer() {
    let dir = TempDir::new("router-lines-unread");
    let data = dir.path();
    builds(data);
    let router = Router::on(data);
    let hundred = |when: &str| {
        // As long as its answers may take at most: what counts is how much of it ran.
        let limit = Limit::of(SOON * 100);
        for _ in 0..100 {
            let answer = router.asked_for("gone.zhost.com");
            assert!(answer.starts_with("HTTP/1.1 502"), "{when}: {answer}");
        }
        eprintln!("{when}: 100 answers in {:?}", limit.ran());
        limit.ran()
    };
    let off = hundred("with no agent");
    let agent = UnixDatagram::bind(data.join(LINES_SOCKET)).unwrap();
    let unread = hundred("with one that never reads");
    drop(agent);
    let gone = hundred("with one that is gone");
    // One that waited would wait for ever. The rest is a busy machine's.
    let most = off * 5 + Duration::from_secs(2);
    assert!(unread < most && gone < most, "off {off:?}, unread {unread:?}, gone {gone:?}");
}
